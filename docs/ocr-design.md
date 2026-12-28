# OCR 缓存与混合搜索设计

- 状态：首版已实现，[当前架构与验证方式](architecture.md#ocr)
- 范围：应用内按需下载 OCR 模型；为已索引图片建立本地 OCR 文本缓存；跨根目录搜索时混合 OCR 文本结果与文件名结果
- 原始设计决策：
  - OCR 引擎首选 **PP-OCR（ONNX）+ `ort`（ONNX Runtime）**
  - 模型文件**不随安装包内置**，由用户在应用内按需下载
  - 混合搜索时 **OCR 命中全部排在文件名命中之前**
  - 查询包含 `*` / `?` 通配符时**只按现有文件名规则搜索**，不查 OCR

下文保留原始设计供对照。首版使用 `pure-onnx-ocr` 和 `tract-onnx` 在 CPU 上执行 PP-OCRv5，模型按需下载。每个根目录使用 SQLite FTS5 字符索引，表结构、命令与任务模式以当前实现为准。

---

## 1. 目标与非目标

### 1.1 目标

- 用户无需安装 Python、Tesseract 等外部程序，安装包也不携带模型文件。
- 在设置页浏览、下载、取消、卸载 OCR 模型；下载有进度、校验和错误提示。
- 对已索引图片建立 OCR 文本缓存，支持增量更新、取消、失败隔离和清理，行为与现有缩略图缓存一致。
- 搜索框一次搜索同时覆盖 OCR 文本和文件名；OCR 命中优先，同一张图只出现一次。
- OCR、缓存构建和搜索全部在本机完成；网络只用于下载模型文件。

### 1.2 非目标

- 不做以图搜图、AI 语义搜索、目标检测、人脸识别或文字翻译。
- 不做 OCR 结果云端同步。
- 不自动识别磁盘上的新增图片；仍需先执行「更新索引」。OCR 任务只处理已在索引中的图片。
- 不支持用户手动输入任意模型 URL；只使用内置目录清单中的模型包。
- 首版不做离线安装包导入、断点续传（作为可选增强）。

---

## 2. 总体架构

现有架构的关键约束：

- 应用级数据库 `imagin.db` 保存根目录、设置、收藏和标签。
- 每个根目录的 `.imagin_cache/cache.db` 保存该目录的图片索引与缩略图状态。
- 全局同一时间只运行一个缓存任务（`JobManager`）。
- 搜索命令 `search_images` 跨根目录只读打开各 `cache.db`，当前只匹配文件名。

新增三块能力：

```text
应用数据目录
├── imagin.db                    # + ocr_models 表、OCR 相关设置
└── models/ocr/<pack-id>/<ver>/  # 下载并校验后的模型包

<root>/.imagin_cache/
├── cache.db                     # files 增加 OCR 状态；新增 ocr_docs、ocr_fts
└── thumbs/                      # 不变

Rust 后端
├── ocr/            # 模型目录、下载与安装、引擎抽象、PP-OCR 实现、文本归一化/分词
└── cache/
    ├── ocr_job.rs  # OCR 任务（新增 CacheJobMode::Ocr / OcrRebuild）
    └── db.rs       # + OCR 表结构迁移、OCR 查询、混合搜索

Vue 前端
├── stores/ocrModels.ts   # 模型列表/下载进度事件
├── components/settings/OcrPage.vue
└── 搜索视图、卡片、灯箱信息面板的命中标记与片段展示
```

模块依赖方向：

```text
搜索/缓存任务 ──> 引擎抽象 OcrEngine ──> PP-OCR(ort) 实现
     │                   │
     └── cache.db <──────┘ 只存文本，不存模型
模型页面 ──> 模型目录 + 下载器 ──> models/ocr/ + imagin.db.ocr_models
```

---

## 3. OCR 引擎与模型包

### 3.1 引擎选型

- 使用 PP-OCR 的 detection + recognition ONNX 模型，方向分类（angle cls）作为可选文件：模型包提供时启用，未提供时跳过。
- 推理使用 `ort`（ONNX Runtime 的 Rust 绑定，具体版本实现时锁定）。
- ONNX Runtime 原生库属于运行时而非模型：推荐随应用打包（各平台按 Tauri 资源或构建脚本放入 bundle），避免首次使用时还要联网拉运行时。**需要在 CI 三平台上验证打包方式与体积**，若 `ort` 的预编译库下载影响 CI 离线构建，则改为构建期缓存或显式 vendored 方案。
- 不依赖系统 Tesseract、Python 或外部可执行文件；模型在进程内加载。

### 3.2 引擎抽象

```rust
pub struct OcrLine {
    pub text: String,
    pub confidence: f32, // 0.0..=1.0，行内识别置信度
    pub bbox: [f32; 4],  // 仅用于排序调试，不写入缓存
}

pub struct OcrOutput {
    pub lines: Vec<OcrLine>,
}

pub trait OcrEngine: Send + Sync {
    fn engine_version(&self) -> &str;
    fn recognize(&self, image: &image::RgbImage) -> Result<OcrOutput, OcrError>;
}

pub fn load_engine(pack_dir: &Path, pack: &ModelPack) -> Result<Box<dyn OcrEngine>, OcrError>;
```

- `OcrEngine` 与具体 ONNX 文件解耦，缓存任务、流水线单测都只依赖 trait；测试使用假引擎。
- 模型包清单里的 `engine` 字段决定加载哪个实现（首版仅 `ppocr-onnx`），`engineVersion` 写入缓存用于失效判断。
- 同一任务内共享一个引擎实例；不同任务由任务线程重新加载，任务结束释放内存。

### 3.3 PP-OCR 推理约定

- 预处理：按模型包声明的参数进行（颜色顺序、均值/方差、最大边长、检测阈值、识别输入高度等）。首版把这些参数作为 PP-OCR profile 的常量/包配置，避免为不同导出模型硬编码。
- 检测：DB 文本检测，输出文本框多边形，按坐标裁剪并做透视或外接框裁剪，再送入识别。
- 识别：按文本行裁剪缩放后做 CTC 解码，字典来自模型包内的字典文件，置信度取行内字符概率均值（或最小值，按实现统一记录并写入文档）。
- 输出顺序：先按文本框纵坐标分行，再按横坐标从左到右排序；同一行内以空格拼接，行与行之间用 `\n`。
- 方向分类仅在模型包提供 `cls` 文件时运行；否则依赖原图 EXIF 方向与正常阅读方向。

### 3.4 模型包与目录清单

目录清单一律内置在可执行文件中（例如 `src-tauri/ocr_models.json`，`include_str!` 加载），不需要额外资源权限；后续如需远程刷新清单，再增加带签名的 HTTPS 清单。

建议结构：

```json
{
  "schemaVersion": 1,
  "packs": [
    {
      "id": "ppocr-v5-mobile-zh-en",
      "version": "1.0.0",
      "displayName": "中文 / 英文（轻量）",
      "languages": ["zh-Hans", "en"],
      "engine": "ppocr-onnx",
      "engineVersion": "1",
      "license": { "name": "Apache-2.0", "url": "https://..." },
      "totalBytes": 26000000,
      "files": [
        { "name": "det.onnx", "url": "https://...", "size": 4700000, "sha256": "<64位hex>" },
        { "name": "rec.onnx", "url": "https://...", "size": 16000000, "sha256": "<64位hex>" },
        { "name": "dict.txt", "url": "https://...", "size": 74000, "sha256": "<64位hex>" },
        { "name": "LICENSE", "url": "https://...", "size": 11000, "sha256": "<64位hex>" }
      ]
    }
  ]
}
```

约束：

- 实际模型文件、版本、体积和 SHA-256 在打包模型包时确定并写入清单，首版至少提供「中英轻量」包，后续可增加高精度或多语言包。
- 每个 `name` 只能是安全的单层文件名（禁止 `/`、`\`、`..`、空字节），下载落点由 `<pack-id>/<version>/<name>` 计算，不使用压缩包，避免解压路径穿越。
- `url` 仅允许 `https://`；清单解析时校验 `sha256` 为 64 位十六进制、`size > 0`、`engine` 已知。
- 清单不写可变远端地址的签名密钥；模型文件完整性依赖 SHA-256 校验。

---

## 4. 模型管理与下载

### 4.1 本地存储

- 根目录：`<app_data_dir>/models/ocr/<pack-id>/<version>/`。
- 下载暂存：`<app_data_dir>/models/ocr/.staging/<pack-id>-<attempt>/`。
- 应用级数据库新增：

```sql
CREATE TABLE IF NOT EXISTS ocr_models (
  pack_id TEXT PRIMARY KEY NOT NULL,
  version TEXT NOT NULL,
  installed_at INTEGER NOT NULL,
  total_bytes INTEGER NOT NULL,
  path TEXT NOT NULL
);
```

- 目录位置可随时由 `app_data_dir` 与 `pack-id/version` 推导，`path` 仅用于校验与排查。
- 模型是全局共享的，不放进任何 `.imagin_cache/`；OCR 文本缓存按根目录保存，移除根目录或删除缓存目录时一并清理。

### 4.2 下载状态机

单次仅允许一个模型下载任务（独立于 `JobManager`，下载期间仍可运行缓存任务；但 OCR 任务需要模型安装完成后才能启动）：

```text
idle ──start──> downloading ──> verifying ──> installing ──> installed
                  │                │              │
                  ├─cancel/error──> idle（清理 staging）
                  └─校验失败──────> 清理 staging，返回可读错误
```

- 使用 `reqwest` 流式写文件（`reqwest` 增加 `stream` 特性，配合 `futures-util::StreamExt`；复用现有 `native-tls` / `system-proxy` 配置）。
- 每个文件下载到 staging 后校验大小与 SHA-256；全部通过后把整个 staging 目录原子重命名到正式目录（Windows 上若旧版本目录存在，先校验新目录，再替换并删除旧版本）；最后写 `ocr_models` 记录。
- 取消或失败时尽力删除 staging；不留下半安装记录。**首版不做断点续传**，重试从头下载；`.part` 机制留作后续增强。
- 下载过程每 ~100ms 或状态切换时发事件，避免逐块发事件淹没前端。
- 安装前检查目标磁盘剩余空间（至少 `totalBytes` 加余量），不足时直接报错。

### 4.3 后端状态与命令

`AppState` 增加 `OcrModelManager`：

- 持有内置目录、当前下载任务（pack id、取消令牌、进度）和互斥锁。
- 下载运行在异步任务/独立线程；锁不跨 `await` 持有，避免阻塞其他命令。
- 卸载模型时：若正在下载该包或存在任何 OCR 缓存任务在运行，则拒绝并提示；否则删除模型目录与 `ocr_models` 记录。已生成的 OCR 文本保留，仍可搜索。

新增 Tauri 命令：

| 命令 | 作用 |
| --- | --- |
| `list_ocr_models` | 返回目录中每个模型包的元数据、安装状态、已安装版本、下载进度 |
| `download_ocr_model(packId)` | 开始下载/安装；已有下载任务或已安装时返回明确结果或错误 |
| `cancel_ocr_model_download()` | 取消当前下载并清理 staging |
| `remove_ocr_model(packId)` | 卸载已安装模型（保留 OCR 文本缓存） |

事件：

- `ocr-model-progress`：`{ packId, phase, fileIndex, fileCount, downloadedBytes, totalBytes, error? }`
- `ocr-models-changed`：安装/卸载/取消后触发，前端刷新模型状态
- OCR 索引变化使用单独的 `ocr-index-changed`（见 5.6），避免普通图库列表无谓刷新。

### 4.4 设置与前置校验

- 设置键（保存在 `imagin.db.settings`）：
  - `ocrEnabled`：总开关，默认 `false`
  - `ocrModelId`：当前使用的模型包 id，默认空（首次下载后可自动选为当前模型）
  - `ocrAutoAfterUpdate`：更新索引后自动补全 OCR，默认 `false`
  - `ocrConcurrency`：OCR 并发数，默认 `min(2, CPU 核数)`，范围 1–4
  - `ocrMinConfidence`：丢弃低置信度文本行的阈值，默认一个保守值（例如 0.5），范围 0–1
- `start_cache_job` 在 `mode` 为 `ocr` / `ocr-rebuild` 时校验：总开关开启、`ocrModelId` 已安装、清单校验通过；否则在任务启动前返回错误，而不是进入任务后失败。
- 模型包版本/引擎版本变化不删除已有 OCR 文本；旧文本仍参与搜索，设置页显示「有 N 张由旧模型识别，可重新识别」。

---

## 5. OCR 文本缓存

### 5.1 存放位置与表结构

所有 OCR 数据保存在各根目录的 `.imagin_cache/cache.db`，与 `files` 表同库：

```sql
-- files 表新增列（旧库由 open_job_conn 迁移补齐）
ALTER TABLE files ADD COLUMN ocr_state TEXT NOT NULL DEFAULT 'pending';
ALTER TABLE files ADD COLUMN ocr_model TEXT;
ALTER TABLE files ADD COLUMN ocr_engine TEXT;
ALTER TABLE files ADD COLUMN ocr_error TEXT;
ALTER TABLE files ADD COLUMN ocr_updated_at INTEGER NOT NULL DEFAULT 0;

CREATE TABLE IF NOT EXISTS ocr_docs (
  id INTEGER PRIMARY KEY,
  rel TEXT NOT NULL UNIQUE,
  text TEXT NOT NULL,           -- 原始识别文本（行间 '\n'）
  norm_text TEXT NOT NULL,      -- 归一化文本，用于匹配与排序
  confidence REAL NOT NULL DEFAULT 0, -- 整张图的平均行置信度
  line_count INTEGER NOT NULL DEFAULT 0,
  model_id TEXT NOT NULL,
  engine_version TEXT NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE VIRTUAL TABLE IF NOT EXISTS ocr_fts USING fts5(
  tokens,
  tokenize = 'unicode61 remove_diacritics 2'
);

CREATE INDEX IF NOT EXISTS idx_files_ocr_state ON files(ocr_state);
```

- `ocr_fts.rowid` 与 `ocr_docs.id` 一一对应，不单独存 `rel`；查询通过 `JOIN ocr_docs` 关联。
- `ocr_docs` 使用整数主键，避免 `rel TEXT PRIMARY KEY` 表在 `VACUUM` 后 rowid 变化导致 FTS 关联错位。
- `ocr_docs` 只保存有文本的结果；没有可识别文字的图片只更新 `files.ocr_state = 'empty'`。
- `files.ocr_state` 取值：
  - `pending`：需要识别（新增、内容变化、迁移旧库、手动设为待处理）
  - `ok`：识别完成且有文本，`ocr_docs` 有对应记录
  - `empty`：识别完成但没有达到置信度阈值的文本，不写 `ocr_docs`
  - `failed`：解码或识别失败，记录 `ocr_error`；增量更新不重试，重新识别时重试
  - `skipped`：图片格式或尺寸策略明确不参与 OCR 时可选使用；首版可先不启用
- `ocr_model` / `ocr_engine` 记录最近一次成功或失败尝试使用的模型与引擎版本；`pending` 时可为空。
- 迁移旧库：`open_job_conn` 补列并建表/建 FTS/索引。旧记录的 `ocr_state` 默认 `pending`，但只有用户运行 OCR 任务时才处理；只读查询绝不执行迁移。

### 5.2 归一化、分词与匹配语义

OCR 文本与文件名各自独立归一化，不改动现有文件名匹配语义：

- 文件名：保持现有 `to_lowercase()` + 通配符/子串规则不变。
- OCR 文本：
  - `normalize_ocr_text`：Unicode NFKC、小写、把换行和连续空白折叠为单个空格并去首尾空白。
  - `tokenize_for_fts`：对 `norm_text` 生成 FTS token 串：
    - 拉丁字母与数字按连续词切分，保留为小写单词；
    - CJK 表意文字、平假名、片假名、韩文音节等按**单字符**切成 token，以空格分隔（例如 `二维码` → `二 维 码`）；
    - 标点、符号、表情不产生 token。
  - 查询同样归一化与分词，用**短语查询**构造 FTS 表达式（程序生成，所有 token 加引号，禁止把用户输入直接拼进 `MATCH`），再对候选用 `norm_text.contains(normalized_query)` 二次确认，保证子串语义与现有文件名搜索一致。
  - 中文单字查询、双字/多字查询都能通过单字 token 的短语匹配工作，不依赖 FTS5 `trigram`（避免 1–2 字查询失效）；英文查询支持跨空格子串确认。
  - 查询只含标点/表情、分词结果为空时跳过 OCR 层级，仅返回文件名命中。
  - 需要验证 `rusqlite` 的 bundled SQLite 是否启用了 FTS5（通过 `PRAGMA compile_options` 或单测确认）；若未启用，需要在构建配置中开启，或退化为在 Rust 侧扫描 `ocr_docs`（作为最后兜底，不作为默认方案）。

原始文本与归一化文本的映射用于生成搜索片段：归一化时为每个归一化字符记录对应的原始字符起始字节位置，找到匹配位置后映射回 `text`，截取前后上下文并折叠换行；片段长度上限建议 120 字符，超长加省略号。

### 5.3 失效与清理规则

必须覆盖所有删除或修改 `files` 的路径：

| 场景 | 行为 |
| --- | --- |
| 新增图片（`apply_scan` 插入） | `ocr_state = 'pending'`，无 `ocr_docs` |
| 内容变化（大小/mtime_ns 变化） | 同一事务内删除该 `rel` 的 `ocr_docs` 与对应 `ocr_fts` 行，清空 `ocr_model/ocr_engine/ocr_error`，`ocr_state = 'pending'` |
| 重建缩略图缓存（`force = true` 且内容未变） | **不触碰 OCR 列与 OCR 表**；「重建缓存」仍只重建缩略图 |
| 文件从索引删除（完整扫描推断、扫描缓存、清理缓存） | 同一事务删除 `ocr_docs` 和 `ocr_fts` 对应行，再删 `files` 行 |
| 清理缓存（`clean`） | 沿用「仅明确不存在才删除」策略；额外删除没有对应 `files` 行的孤儿 `ocr_docs` / `ocr_fts` 行 |
| 扫描不完整或文件不可访问 | 保守保留已有 OCR 记录，不推断删除 |
| 模型/引擎版本变化 | 不删除旧文本；搜索继续使用已有 `ocr_docs`；增量 OCR 任务会把模型/引擎不匹配的记录重新识别 |
| 移除根目录并删除缓存 | 删除 `.imagin_cache` 即一并删除 |

删除 `ocr_docs` 与 `ocr_fts` 时统一走一个事务内辅助函数（先按 `ocr_docs.id` 删 FTS rowid，再删文档，再写 `files` 状态），避免多处手写 SQL 漏删。

### 5.4 OCR 任务

`CacheJobMode` 新增：

- `ocr`：增量识别。待处理集合为 `ocr_state = 'pending'`，或 `ocr_model/ocr_engine` 与当前激活模型/引擎不匹配的记录（任何状态，包括 `failed`）；`failed`/`empty` 且模型与引擎匹配的记录不自动重试。
- `ocr-rebuild`：强制重新识别当前索引中的全部图片。

任务流程（新增 `cache/ocr_job.rs`，或放在新 `ocr` 模块并由 `job.rs` 调度）：

1. 校验设置、模型安装与清单；加载并校验模型文件，初始化引擎；失败则任务直接返回错误，不写任何 `failed` 记录。
2. 查询待处理列表（`rel`、`size`、`ext`、当前指纹信息）；为空则直接完成。
3. 线程池并行（线程数由 `ocrConcurrency` 控制，最多 4）：
   - 读取原图并解码：应用 EXIF 方向、限制异常尺寸（复用现有图片尺寸/像素上限与解码错误分类）、透明通道合成到白色背景、GIF 取首帧、统一转为 RGB。
   - 若长边超过 `maxSide`（建议默认 2500px，可放入引擎配置/开发者选项）则等比缩小；OCR 使用原图而非缩略图，避免小字丢失。
   - 调用 `OcrEngine::recognize`；过滤低置信度行；把行按 `\n` 拼接为原始文本，并生成 `norm_text`、`tokens`、整图平均置信度、行数。
   - 单张取消在任务之间检查（ONNX 单次推理不可中断）；取消时不写未完成项，保留 `pending`。
4. 主线程按批（例如每批 16 张或约 200ms）在事务中写库：
   - `ok`：先删旧 `ocr_docs`/`ocr_fts`，插入新文档与 FTS，更新 `files` 状态、模型、引擎、更新时间、错误置空。
   - `empty`：删除旧文档与 FTS，更新 `files` 状态与模型/引擎。
   - `failed`：删除旧文档与 FTS，记录截断至 300 字符的 `ocr_error`、尝试的模型/引擎和状态 `failed`。
   - 事务复用 `prepare_cached`，批量提交后发出进度事件。
5. 收尾：若取消信号在最后一张完成后才到达，不标记为已取消（沿用缩略图任务语义）；任务结束释放引擎；通知前端 OCR 索引变化。

并发与内存：

- OCR 不再使用缩略图的 `DecodeBudget` 做像素级精确估算，但单张解码受统一尺寸上限保护；并发数默认 1–2，避免拉满 CPU。
- 引擎 Session 只加载一次，由 worker 共享只读推理（如果 `ort` Session 的并发调用在目标平台表现不佳，再用互斥锁串行推理；实现时用基准确认）。

与现有任务系统：

- 使用同一个 `JobManager`，仍是全局单任务，复用取消、panic 捕获、任务队列与进度弹层。OCR 任务不经过目录扫描，只读已索引记录；新图片需先执行「更新索引」。
- `JobProgress` / `JobDone` 增加 OCR 专用字段（带 serde 默认值，兼容旧前端）：`ocrEmpty`（无文字张数）；`succeeded` 表示有文本的成功张数，`failed` 表示失败张数，`processed` 与 `total` 语义保持「已处理 / 待处理」。其余仅缩略图相关的字段在 OCR 模式下为 0。
- 前端 `job.ts` 增加 `ocr` / `ocr-rebuild` 的 `MODE_LABELS` 与完成/取消提示文案；OCR 完成后发 `ocr-index-changed { rootId }`，前端只在当前处于搜索视图时重新执行搜索，并刷新根目录 OCR 计数与设置页统计，不重载普通图库列表。
- 「更新索引后自动补全 OCR」为可选设置：默认关闭；开启时由前端在 `update` 任务完成后，若模型已安装且 OCR 已启用，自动入队一次 `ocr` 任务（避免后端隐式串任务导致进度语义混乱）。

管理入口：

- 各根目录的 OCR 进度通过 `RootInfo` 新增 `ocrCount`（`ok + empty` 的数量，表示已识别完成）展示，`root_stats` 同步返回。
- 设置页为每个可用根目录提供「识别未处理图片」「重新识别全部」按钮，走现有前端任务队列（`enqueue(rootId, 'ocr' | 'ocr-rebuild')`），与更新索引/清理缓存互斥排队。
- 「清理缓存」的完成提示补充清理的 OCR 记录数（可复用或扩展 `JobDone` 字段）。

---

## 6. 混合搜索

### 6.1 查询分流

```text
query.trim() 为空 -> 空结果
包含 '*' 或 '?' -> 仅文件名搜索（保持现有实现，不查 OCR）
否则 -> 混合搜索：
  1) 文件名命中（现有规则，不变）
  2) OCR 命中（存在 OCR 表的根目录逐个查 FTS + Rust 确认）
  3) 按 (root_id, rel) 合并去重
  4) 显式层级排序：OCR 层在前，文件名层在后
  5) 返回带命中信息的搜索结果
```

- 通配符只作用于文件名，OCR 文本把 `*` / `?` 当普通字符不参与分词；这是明确的产品语义，需同步写入 README 与界面提示文案。
- OCR 搜索忽略文件夹选择、跨所有可用根目录，与现有文件名搜索一致；离线根目录直接跳过。
- 旧缓存库没有 OCR 表、或 OCR 查询出错时，静默降级为文件名结果（可记日志），不能导致整个搜索失败。

### 6.2 返回结构与命令

`search_images` 命令改为返回 `SearchHit` 列表（应用内部命令，可直接调整，不保留旧结构）：

```rust
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchMatch {
    Ocr,
    Filename,
    Both,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    #[serde(flatten)]
    pub item: ImageItem,
    pub matched: SearchMatch,
    /// OCR 命中时的原文片段；文件名命中为 None
    pub snippet: Option<String>,
}
```

- `ImageItem` 本身不增加持久化字段；前端 `ImageItem` 类型增加可选 `matched?: 'ocr' | 'filename' | 'both'` 与 `snippet?: string | null`，`library.ts` 收到 `SearchHit[]` 后直接把附加字段合并进列表项，现有卡片和灯箱组件继续复用。
- 排序细节（层级、分数、置信度等）只保留在搜索结果结构中，不需要暴露给前端；前端只根据 `matched` 与 `snippet` 展示。

### 6.3 排序规则

排序键第一项是命中层级，**OCR 恒在文件名之前**，不比较两层的数值分数：

```text
OCR 命中层
  > 文件名命中层
```

OCR 层内部按以下顺序比较（均从高到低优先）：

1. 匹配质量：
   - `norm_text == normalized_query`：整段完全相等（100）
   - 归一化后存在某一行（按原 `\n` 分行后归一化并 trim）等于查询：整行相等（90）
   - 存在某行以查询开头：行前缀（80）
   - 其余子串命中（60）
2. 查询在 `norm_text` 中出现的次数（封顶，例如按 16 次封顶，避免超长文本刷分）
3. 整图平均置信度（量化到毫秒整数或固定小数位，保证排序稳定）
4. 归一化文本长度更短者优先（更精确的图片更靠前）
5. 文件名小写升序、相对路径小写升序、根目录 id 升序（与现有稳定排序一致）

文件名层内部完全沿用现有规则：完全匹配 100 > 前缀 80 > 子串 60；同分按文件名小写、相对路径小写、根目录 id 升序。

合并去重：

- 以 `(root_id, rel)` 为 key。先收集文件名命中，再合并 OCR 命中：
  - 仅文件名命中：`matched = filename`，`snippet = None`
  - 仅 OCR 命中：`matched = ocr`，带片段
  - 两者都命中：`matched = both`，归入 OCR 层参与 OCR 排序，保留 OCR 片段
- 每张图最多一条结果，不出现文件名命中和 OCR 命中各占一行的情况。

### 6.4 查询实现与性能

对每个可用根目录的只读连接：

- 文件名层：沿用现有 `register_name_filter` + 全表扫描 + Rust 计分。
- OCR 层：
  1. 检查 `sqlite_master` 是否存在 `ocr_fts` / `ocr_docs`，不存在则跳过该根目录的 OCR 查询。
  2. 归一化并分词查询；无 token 则跳过。
  3. 执行 FTS 短语匹配，直接 JOIN `ocr_docs` 与 `files`，一次取回候选的完整 `ImageItem` 列和文档文本/置信度/行数。例如：

     ```sql
     SELECT <image_columns>,
            d.rel, d.text, d.norm_text, d.confidence, d.line_count
     FROM ocr_fts
     JOIN ocr_docs d ON d.id = ocr_fts.rowid
     JOIN files f ON f.rel = d.rel
     WHERE ocr_fts MATCH ?1
     ```

  4. 在 Rust 侧用 `norm_text.contains(normalized_query)` 二次确认，计算匹配质量、出现次数与片段。
- 结果数量目前与文件名搜索一样一次返回全量，不分页。若实际库中出现极常见查询导致结果过多，再考虑上限与「仅显示前 N 条」提示；首版先保持与现有搜索一致的返回形态。
- 搜索仍由回车触发；输入过程不请求后端。

### 6.5 搜索界面呈现

- 搜索框占位与说明文案更新为同时搜索文件名和图片文字的表述；含通配符时只搜文件名的规则在帮助/设置文案中说明。
- 搜索视图下每张卡片增加命中标记（文字标签而非仅靠颜色）：`OCR`、`文件名`、`OCR + 文件名`（对应 `matched` 的 `ocr` / `filename` / `both`）。
- OCR 命中卡片在文件名下方显示一行截断的原文片段（仅搜索视图，普通浏览视图不显示）。
- 灯箱信息面板增加「识别文本」区块：展示完整 OCR 原文、识别模型与时间，支持复制文本；无文本的图片不显示或显示「未识别到文字」。
- 搜索无结果且 OCR 未启用/模型未安装/当前没有 OCR 缓存时，在空状态给出一行非侵入提示与「前往 OCR 设置」入口；OCR 正常启用且已有缓存时不额外提示。

---

## 7. 设置与前端页面

### 7.1 新增设置页

- 新增 `src/components/settings/OcrPage.vue`，`SettingsSection` 增加 `ocr`，导航放在「图库管理」分组下（缓存之后），标签建议「OCR 文本搜索」，设置搜索索引同步加入关键词（OCR、文字识别、搜图、模型下载等）。
- 页面内容建议：
  1. **总开关**：启用 OCR 文本搜索（对应 `ocrEnabled`）。
  2. **模型管理**：卡片列表展示每个模型包的名称、语言、版本、体积、许可证、来源说明和安装状态；操作按钮：下载（带进度与取消）、重新下载/更新、卸载；显示当前使用的模型选择；下载状态全局显示，离开页面重新进入仍能看到进度。
  3. **识别参数**：当前模型、并发数、最低置信度；高级参数（最大边长）放入开发者选项或折叠区；「更新索引后自动补全 OCR」开关。
  4. **各文件夹 OCR 缓存**：每个可用根目录显示 `已识别 / 图片总数`、是否有未处理或旧模型记录、模型版本；按钮「识别未处理」「重新识别全部」「清除 OCR 文本」（清除只删 OCR 文档与状态，保留缩略图缓存）。
  5. 模型下载不阻塞其他缓存任务；若当前有 OCR 任务在运行，禁用卸载按钮并说明原因。

### 7.2 前端状态

- 新增 `src/stores/ocrModels.ts`：启动时调用 `list_ocr_models`，监听 `ocr-model-progress` 与 `ocr-models-changed`；保存模型列表、当前下载进度、错误信息；下载完成/失败通过现有 toast 提示。
- `src/api/types.ts` / `backend.ts` / `library.ts` / `job.ts` / `Toolbar.vue` / `ImageCard.vue` / `LightboxInfoPanel.vue` / 设置页 catalog、nav、SettingsDialog 按上述设计扩展。
- `RootInfo` 增加 `ocrCount`，`RootListPanel` 等现有使用处无需必须展示，但设置页与搜索提示会使用。
- README 与 `docs/architecture.md` 实现时同步更新，并移除 README 中「不包含 OCR」的已知限制描述。

---

## 8. 错误、边界与安全

- **完全本地识别**：除模型下载外不发起任何网络请求；OCR 文本只写入本地 `.imagin_cache/cache.db`。
- **模型完整性与安全**：仅 HTTPS；固定目录清单；逐文件 SHA-256 校验；不解析压缩包；模型文件名做白名单校验；不执行模型包内任何脚本。
- **下载异常**：断网、超时、HTTP 非 2xx、大小不符、哈希不符、磁盘不足、取消都要返回可读中文错误，并且不能留下被 `ocr_models` 视为已安装的目录；应用异常退出后启动时清理残留 `.staging`。
- **模型运行异常**：模型文件损坏或版本不兼容导致加载失败时，OCR 任务以明确错误结束，不把图片标记为 `failed`；单张图片失败只标记该图片，不中断任务。
- **图片解码**：沿用异常尺寸拒绝规则（单边 > 65535px 或总像素 > 2 亿等）与 EXIF 方向；透明 PNG 合成白底；GIF 取首帧；格式不支持时沿用现有解码错误分类。
- **取消与中断**：取消后已提交批次保留，未处理项保持 `pending`，下次增量 OCR 继续；应用崩溃后未完成项仍为 `pending`。
- **旧缓存兼容**：旧版本缓存库无 OCR 表和列时，列表、缩略图、文件名搜索行为不变；只有写入任务打开连接时迁移。
- **性能与资源**：OCR 并发默认 1–2、可配置上限 4；长文本限制存储长度（例如单张最多 20,000 字符，超出截断并记录错误或标记成功但截断，需在实现时确定并写入测试）；避免一张大段文字图片拖慢 FTS。
- **许可证**：模型包内附带 LICENSE 文件，界面展示许可证名称与链接；目录清单中记录来源。
- **CI 离线**：单元测试不下载真实模型、不访问网络；真实 PP-OCR 识别测试通过环境变量或手动命令触发。

---

## 9. 测试与验收

### 9.1 Rust 单元测试

- 缓存迁移：旧 `cache.db` 补列/建表；只读连接打开旧库时 OCR 查询降级、不报错、不写库。
- 失效规则：内容变化删除 OCR 文档/FTS 并重置 `pending`；`rebuild` 缩略图不触碰 OCR；删除文件与「清理缓存」清理孤儿 OCR/FTS；扫描不完整保留 OCR 记录；`ocr_rebuild` 强制重跑。
- OCR 任务（假引擎）：成功/空文本/失败/取消/批次事务/panic 兜底；模型加载失败不写 `failed`；状态与 `ocr_count` 统计正确。
- 文本处理：NFKC、大小写、空白折叠；中英文混合分词；中文单字、双字查询；含标点/引号/FTS 操作符的查询不被当作 FTS 语法；`norm_text` 确认过滤 FTS 假阳性；片段映射不越界、正确加省略号。
- 搜索排序与合并：OCR 恒在文件名之前；OCR 层内质量/次数/置信度/长度排序；同图双命中合并为 `both`；通配符只返回文件名命中；无 OCR 表/OCR 查询错误时降级。
- 模型管理：清单校验（非法 URL/哈希/文件名被拒绝）；下载器使用本地测试替身或注入的 fetch 实现验证成功、哈希失败、取消清理、`.staging` 清理、单下载互斥；`remove_ocr_model` 在下载/OCR 任务期间被拒绝。
- FTS5 可用性测试与性能基准：在 `examples/bench_cache_queries.rs` 或新增示例中补充大库 OCR 查询延迟基线。

### 9.2 引擎测试

- PP-OCR 预处理/后处理（letterbox 缩放、坐标还原、CTC 解码、字典映射、阅读顺序）用固定小输入做纯函数测试，不依赖真实模型。
- 真实模型冒烟测试作为手动/可选测试：用几张中英文截图/照片验证识别文本与置信度，并记录在开发文档中。

### 9.3 前端检查

- 类型检查、ESLint 覆盖新增类型、store、设置页与卡片模板。
- 可在现有 `scripts/*.test.mjs` 中为纯函数（例如搜索命中标记到展示文案的映射、模型体积格式化）补测试。

### 9.4 验收标准

- 未下载模型时不显示任何 OCR 相关错误，搜索仅按文件名工作；设置页可完成模型下载、取消、卸载与校验失败提示。
- 下载模型并运行 OCR 后，可搜索图片中的中英文文字；OCR 命中全部排在文件名命中前；同一图片不重复出现；通配符查询只返回文件名结果。
- 修改原图并执行「更新索引」后旧 OCR 文本不再命中，重新运行 OCR 可恢复；删除图片/清理缓存后 OCR 数据同步清理。
- 旧版 `.imagin_cache/cache.db` 升级后可直接浏览和按文件名搜索，不因 OCR 迁移破坏现有数据。
- 取消、断网、损坏图片、超大图片、模型损坏均能给出可读错误或安全降级，不产生半安装模型或错误命中。

---

## 10. 实施阶段

1. **M0 技术验证**：确认 `ort` 在三平台的链接/打包方式与 CI 影响；确认 bundled SQLite 的 FTS5 可用；选定首批 PP-OCR 模型文件、版本、SHA-256 与许可证，生成内置目录清单初稿。
2. **M1 模型管理**：目录清单解析、`OcrModelManager`、下载/校验/安装/卸载命令与事件、`ocr_models` 表、设置页模型管理 UI、下载状态 store 与测试。
3. **M2 OCR 引擎与缓存**：`OcrEngine` 抽象和 PP-OCR 实现；`cache.db` 迁移、`ocr_docs`/`ocr_fts`；OCR 任务模式、进度/取消/清理；设置页 OCR 开关、参数和文件夹识别入口；假引擎全流程测试。
4. **M3 混合搜索**：`SearchHit` 返回结构、FTS 查询与 Rust 确认、排序/去重/片段；前端搜索视图命中标记、片段、灯箱识别文本；搜索降级与测试。
5. **M4 完善**：自动 OCR 选项、多语言/高精度模型包、基准与文档（README、architecture.md、状态归属文档）、可选断点续传与更多 UI 打磨。

---

## 11. 待实现时确认的细节

- `ort` 当前稳定版本与三平台原生库打包/CI 缓存方案（M0 验证后再定 Cargo 依赖与打包配置）。
- 首批 PP-OCRv5 模型的具体导出文件、输入输出形状、是否带方向分类器，以及目录清单中的实际 URL/大小/SHA-256。
- 保存文本长度上限、最低置信度默认值、最大边长默认值：先用保守默认并通过真实图片样本调优。
- 搜索命中摘要与卡片片段的具体排版（是否在所有卡片显示一行片段、截断宽度），以及是否需要 `ocr:` / `file:` 显式过滤前缀（作为后续增强）。
- 模版更新后的旧 OCR 结果是否在设置页提供「一键重新识别旧模型结果」批量入口（建议提供，本期可先只显示数量）。
