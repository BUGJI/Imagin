# 语义搜图（文搜图）设计：可模板化远端 API + 本地 ONNX + 向量缓存

- 状态：设计稿，尚未实现
- 范围：为已索引图片建立向量缓存；用自然语言文本跨根目录搜索图片；可选对召回结果做多模态精排
- 与现有功能的关系：文件名搜索与 OCR 文字搜索保持不变；语义搜图是搜索框的独立模式，复用同一套搜索视图与卡片

关键决策摘要：

- 不内置 Ollama / llama.cpp / 独立推理服务；只提供两种运行模式：**远端 HTTP API（请求模板可编辑）** 与 **本地 ONNX 模型包（应用内按需下载）**。
- 远端请求不写死任何厂商协议，统一用 **文本模板 + 占位符替换** 描述 URL、请求头、请求体与响应提取路径；软件内置经过验证的预设模板，多数情况用户只需填 API Key，高级用户可完全自定义。
- 模板只是数据，不执行脚本；占位符**单次替换**、值做 JSON 转义与头部/URL 安全处理；API Key 存系统钥匙串，不写入数据库、不写日志、不回显给界面。
- 向量缓存按根目录放在 `.imagin_cache/cache.db`，以 **向量空间键（spaceKey）** 隔离不同模型/参数；沿用 OCR 的触发器失效、任务队列与失败隔离语义。
- 首版检索为内存中的暴力余弦检索，不引入向量数据库；精排（rerank）只发生在查询期，不产生缓存，作为可选的第二阶段。
- 远端模式必须由用户显式确认隐私风险（图片与查询会发送到该主机）；本地模式除下载模型外不联网。

---

## 1. 目标与非目标

### 1.1 目标

- 用户无需安装外部程序：本地模式在设置页下载模型包后即可建立向量并搜索。
- 远端模式可对接任意接受图片/文本、返回向量的 HTTP JSON 接口，包括 OpenAI 兼容服务、云端多模态嵌入服务、自建 vLLM / SGLang 等；用户可自行编写请求模板，也可从内置预设起步只填 Key。
- 模型换代或换服务只改配置，不改代码；同一根目录可同时保留多个向量空间的向量，不因切换模型而丢失或混用。
- 建立向量支持增量更新、取消、失败隔离、清理，行为与缩略图缓存、OCR 缓存一致。
- 搜索：输入自然语言，经激活的配置把查询文本转成向量，返回按相似度排序的图片（top-K + 最低相似度）；可选调用精排模型重排候选。
- 提示并约束安全与隐私风险：明确上传范围、最小化上传数据（去除 EXIF 元数据、缩放重新编码）、密钥安全存储。

### 1.2 非目标

- 不做以图搜图入口（虽然图片向量已存在；后续可作为独立功能）、不做目标检测、人脸识别、图片描述生成。
- 不自动监听磁盘；新图片仍需先执行「更新索引」，向量任务只处理索引中的图片。
- 不支持用户自定义本地 ONNX 模型文件；本地模式只使用内置目录清单中的模型包。
- 不支持 SSE / 流式响应、二进制或非 JSON 响应；不支持在模板里写脚本、表达式或条件分支。
- 不在首版支持把 OCR 文本、标签、文件名与图片混合嵌入；不在首版支持关键词结果与语义结果混合排序。
- 不做向量云端同步；不内置推理服务进程。

---

## 2. 总体架构

```text
应用数据目录
├── imagin.db                         # + embedding_profiles / rerank_profiles / saved_templates
├── models/embedding/<pack-id>/<ver>/ # 本地 ONNX 模型包（按需下载、SHA-256 校验）
└── 系统钥匙串                         # 远端配置的 API Key（不落库）

<root>/.imagin_cache/
├── cache.db                          # files 不变；新增 embedding_vectors / embedding_attempts 与触发器
└── thumbs/

Rust 后端（src-tauri/src/embedding/）
├── template.rs      # 占位符解析、渲染、转义、校验；响应路径提取
├── catalog.rs       # 内置远端预设、本地模型包清单（include_str! 加载）
├── profile.rs       # 配置档、spaceKey、imagin.db 存取、钥匙串
├── remote.rs        # HTTP 客户端：embedding / rerank、重试、错误分类、脱敏
├── local/           # 本地模型包管理（复用/抽取 OCR 下载校验逻辑）+ ONNX 推理 + 分词器
├── preprocess.rs    # 原图解码、EXIF、缩放、重编码、base64 / data URL（远端）
├── index.rs         # cache.db 表结构、向量读写、清理、统计
├── vector_cache.rs  # 查询时内存向量缓存 + 暴力检索
├── job.rs           # 嵌入任务（挂到 JobManager）
└── search.rs        # 语义搜索、候选解析、精排编排

Vue 前端
├── stores/embedding.ts                # 配置档、预设、本地模型状态/下载进度、覆盖率统计
├── components/settings/EmbeddingPage.vue
├── 搜索框模式切换、搜索视图结果分数/精排按钮/覆盖提示
└── api/types.ts / backend.ts / stores/job.ts / stores/library.ts 扩展
```

模块依赖方向：

```text
嵌入任务 ──> EmbeddingBackend 抽象 ──> 远端模板实现 / 本地 ONNX 实现
    │                  │
    └── cache.db <─────┘ 只存向量与尝试记录，不存模型与密钥
语义搜索 ──> vector_cache ──> cache.db（只读）
语义搜索 ──> 模板实现（查询文本向量 / 精排），失败不影响关键词搜索
设置页 ──> 预设目录 + 配置档 + 下载器 + 钥匙串
```

### 2.1 向量空间（space）概念

向量只在**同一模型、同一维度、同一指令、同一预处理**下可比。把这些因素哈希成 `spaceKey`：

```text
spaceKey = sha256(canonicalJson({
  kind:              "remote" | "local",
  endpoint:          远端：scheme + host + port + path（不含 query，query 可能含 key）；
                     本地："onnx:" + packId + "@" + packVersion
  model:             远端：模型标识
  dim:               输出维度
  queryInstruction:  查询侧指令（英文，默认模板给定）
  docInstruction:    文档/图片侧指令（默认空）
  preprocess:        远端：{ maxSide, format, quality }；本地：模型包声明的预处理版本
  renderFingerprint: 远端：sha256(imageBody + "\0" + textBody)；本地：空
}))
```

- `spaceKey` 不包含 API Key、请求头、响应路径，避免这些非语义配置影响复用。
- 修改上述任一字段即视为新向量空间：旧向量保留但不再被新配置命中，设置页列出「旧空间」及张数，可清理。
- 同一根目录的 `cache.db` 可并存多个 `spaceKey` 的向量；搜索只用当前激活配置的 `spaceKey`。

---

## 3. 配置模型：模板、预设与配置档

### 3.1 远端请求模板

一份模板描述「怎么发请求、怎么取结果」。**嵌入模板**与**精排模板**分开；嵌入模板必须同时提供 `imageBody` 与 `textBody`（不同接口对图片和文本的请求体结构常常不同，例如 content parts 的 `type` 不一样）。

嵌入模板结构（示例值仅示意，内置预设以 M0 实测结果为准）：

```json
{
  "schemaVersion": 1,
  "id": "custom-qwen3-vl-embedding",
  "name": "Qwen3-VL-Embedding（OpenAI 兼容）",
  "modalities": ["text", "image"],
  "model": "Qwen/Qwen3-VL-Embedding-2B",
  "defaults": {
    "dim": 2048,
    "queryInstruction": "Retrieve images relevant to the user's query.",
    "docInstruction": "",
    "maxSide": 768,
    "format": "jpeg",
    "quality": 85
  },
  "request": {
    "url": "https://api.siliconflow.cn/v1/embeddings",
    "headers": [
      { "name": "Authorization", "value": "Bearer {api_key}" },
      { "name": "Content-Type", "value": "application/json" }
    ],
    "imageBody": "{\"model\":\"{model}\",\"input\":\"{image_data_url}\",\"dimensions\":{dimensions},\"encoding_format\":\"float\"}",
    "textBody": "{\"model\":\"{model}\",\"input\":\"{text}\",\"dimensions\":{dimensions},\"encoding_format\":\"float\"}"
  },
  "response": {
    "embeddingPath": "data[0].embedding"
  },
  "docsUrl": "https://example.com/api-docs",
  "verifiedAt": "2026-01-01"
}
```

精排模板结构：

```json
{
  "schemaVersion": 1,
  "id": "custom-qwen3-vl-rerank",
  "name": "Qwen3-VL-Reranker（OpenAI 兼容 / vLLM）",
  "model": "Qwen/Qwen3-VL-Reranker-2B",
  "defaults": {
    "instruction": "Retrieve images relevant to the user's query.",
    "maxSide": 512,
    "format": "jpeg",
    "quality": 80
  },
  "request": {
    "url": "https://example.com/v1/rerank",
    "headers": [
      { "name": "Authorization", "value": "Bearer {api_key}" },
      { "name": "Content-Type", "value": "application/json" }
    ],
    "body": "{\"model\":\"{model}\",\"query\":\"{query}\",\"documents\":[{documents}],\"instruction\":\"{instruction}\"}",
    "documentTemplate": "{\"image\":\"{image_data_url}\"}"
  },
  "response": {
    "listPath": "results",
    "scorePath": "relevance_score",
    "indexPath": "index",
    "order": "index",
    "scoreTransform": "none"
  }
}
```

### 3.2 占位符与渲染规则

占位符写作 `{name}`，`name` 匹配 `[a-z][a-z0-9_]*`；字面量 `{name}` 写作 `{{name}}`（`{` 后不是 `{identifier}}` 形式时不转义，JSON 对象的花括号不受影响）。未知占位符在校验时报错。

| 占位符 | 作用域 | 插入方式 | 含义 |
| --- | --- | --- | --- |
| `{api_key}` | URL / 请求头 / 请求体 | 文本 | 当前配置档的密钥；缺省时渲染失败并给出明确错误 |
| `{model}` | URL / 请求头 / 请求体 | 文本 | 配置档的模型标识 |
| `{text}` | 仅嵌入 `textBody` | 文本（JSON 字符串内转义） | 搜索查询文本 |
| `{image_base64}` | 嵌入 `imageBody`、精排文档模板 | 文本 | 预处理后图片的纯 base64（不含前缀） |
| `{image_data_url}` | 嵌入 `imageBody`、精排文档模板 | 文本 | `data:image/jpeg;base64,<...>` 形式 |
| `{image_mime}` | 同上 | 文本 | `image/jpeg`（或配置的格式） |
| `{instruction}` | 嵌入两体、精排体 | 文本 | 当前配置档的指令（空字符串合法） |
| `{dimensions}` | 嵌入两体 | **原始 JSON** | 配置档的维度数字，如 `2048` |
| `{query}` | 精排体 | 文本（JSON 字符串内转义） | 精排查询文本 |
| `{documents}` | 精排体 | **原始 JSON** | 把每个候选按 `documentTemplate` 渲染后用 `,` 连接 |

渲染规则：

- 在 JSON 请求体中，**文本类占位符**替换为 JSON 字符串转义后的内容（引号、反斜杠、控制字符、`\uXXXX` 等），模板作者写 `"input": "{text}"` 即可，不需要自己加引号或转义。
- **原始 JSON 占位符**（`{dimensions}`、`{documents}`）原样插入，不得放在字符串引号内；放入后整体必须仍是合法 JSON。
- 替换**单次完成**：插入的值不会再次被当作模板解析。例如查询文本里写了 `{api_key}`，它只会作为普通文字出现（嵌入/精排不会把它发给任何地方；也防止了密钥被拼进请求体）。
- URL 中的占位符统一做百分号编码，避免 `&`、`/`、`?` 等字符破坏 URL 结构；请求头中的值先替换，若结果含 CR/LF 或控制字符则拒绝发送（防头注入）。
- 请求头 `name` 不允许占位符，且只能是合法 HTTP token 字符。
- 模板作者无法在 URL/头/体中混入未声明的环境变量或本地文件内容；渲染函数只接受上面表中的值。

响应提取路径语法：`a.b[0].c`，空字符串表示根节点本身。路径只允许字母/数字/下划线/点与 `[非负整数]`。

- 嵌入响应：`embeddingPath` 必须取到数字数组；长度必须等于配置档 `dim`，全部有限；否则报「响应维度/解析错误」。服务端可能返回已归一化向量，客户端仍统一做 L2 归一化后再存（零向量报错）。
- 精排响应：`listPath` 取到数组；`scorePath` 在每个元素内取分（或空串表示元素本身是数字）。`order: "index"` 时用 `indexPath` 取文档下标（必须覆盖 `0..n-1` 且不重复）；`order: "input"` 时按返回顺序对应输入顺序。`scoreTransform`: `none` / `sigmoid`（`1/(1+e^-x)`，用于返回 logit 的接口）。

### 3.3 模板校验与「测试」

保存配置档或模板前执行纯本地校验：

1. 占位符白名单与作用域检查（如 `{query}` 不出现在嵌入模板，`imageBody` 至少引用一个图片占位符，`textBody` 引用 `{text}`，精排体引用 `{documents}` 且 `documentTemplate` 引用图片占位符）。
2. 用样例值（图片为 1×1 JPEG 的 base64、查询 `"sample"` 等）渲染 `imageBody`、`textBody`、`body`、`documentTemplate`，分别 `serde_json::from_str` 必须成功；头/URL 安全检查通过。
3. 静默路径语法检查。

「测试」按钮（需要联网或加载模型）执行一次真实调用：

- 远端嵌入：嵌入内置探针图（程序生成的小 JPEG，不读取用户图片）与一句文本，验证 HTTP 状态、JSON 解析、路径命中、维度、数值有限、归一化成功；报告耗时与维度。同时做一次精排调用（若有候选模板）验证分数解析与下标覆盖。
- 本地：加载模型并完成同样探针，报告耗时。
- 失败信息必须可操作：例如「401：API Key 无效或未授权」「响应中没有找到 data[0].embedding」「返回维度 1024，与配置的 2048 不一致」「响应不是合法 JSON（前 200 字符已脱敏）」。
- 探针结果只做结构性校验，不做语义相关性断言（模型理解能力不在配置校验范围）。

### 3.4 内置预设目录

- 清单内置在二进制中（`src-tauri/embedding_presets.json`，`include_str!` 加载），结构含 `embeddingPresets`、`rerankPresets`、`localPacks`；后续如需远程刷新再引入签名 HTTPS 清单（不属首版）。
- 首版只收录**实际联网验证过**的预设（`verifiedAt` 字段），候选包括：
  - 硅基流动（SiliconFlow）：Qwen3-VL-Embedding-2B / 8B、Qwen3-VL-Reranker-2B / 8B（图片以 base64 data URL 传入，M0 实测字段后固化）；
  - 通用 OpenAI 兼容多模态嵌入 / 精排（适用于自建 vLLM ≥ 0.14 等，用户填自己的 base URL 与模型名）；
  - 本地模型包：轻量图文嵌入 ONNX 包（中文优先，如 Chinese-CLIP 类；英文如 SigLIP / MobileCLIP 类），具体选型见 M0。
- 部分服务（如纯文本 embedding 服务）不支持图片输入，不得作为文搜图预设；界面选择预设时展示「是否支持图片」。
- **配置档保存的是预设的完整快照**（URL、头、体、响应路径、默认值）。应用升级更新了内置预设不会改动已有配置档；设置页可提示「预设已更新」并展示差异，由用户决定是否应用（应用后按新配置重算 `spaceKey`）。
- 预设只是起点：用户可「另存为自定义配置」随意修改模板；也可把自定义模板另存为「我的模板」（`saved_templates` 表）供新建配置时复用。

### 3.5 本地 ONNX 模型包

- 存储位置：`<app_data_dir>/models/embedding/<pack-id>/<version>/`，下载暂存目录 `.staging/`；下载、校验、原子重命名、取消、卸载复用/抽取 OCR 的 `ModelManager` 逻辑（单一下载任务、逐文件大小 + SHA-256、不解析压缩包）。
- 每个模型包包含：图片编码器 ONNX、文本编码器 ONNX、分词器文件与配置、许可证文件、包清单（内置）。
- 清单字段（示意）：

```json
{
  "id": "clip-zh-mobile-v1",
  "version": "1.0.0",
  "displayName": "中文图文轻量模型",
  "dim": 512,
  "modalities": ["text", "image"],
  "instructionAware": false,
  "queryTemplate": "",
  "preprocess": {
    "version": 1,
    "maxSide": 224,
    "resize": "shortest_side_then_center_crop",
    "mean": [0.48145466, 0.4578275, 0.40821073],
    "std": [0.26862954, 0.26130258, 0.27577711],
    "interpolation": "bicubic"
  },
  "tokenizer": { "kind": "bert-vocab", "vocab": "vocab.txt", "maxTokens": 52 },
  "files": [
    { "name": "vision.onnx", "url": "https://...", "size": 123, "sha256": "..." },
    { "name": "text.onnx", "url": "https://...", "size": 456, "sha256": "..." },
    { "name": "vocab.txt", "url": "https://...", "size": 789, "sha256": "..." },
    { "name": "LICENSE", "url": "https://...", "size": 42, "sha256": "..." }
  ],
  "license": { "name": "Apache-2.0", "url": "https://..." }
}
```

- 推理运行时：M0 在 `tract-onnx`（与现有 OCR 技术栈一致、纯 Rust、无额外原生库）与 `ort`（性能更好、需处理三平台原生库打包与 CI 体积）之间做基准后选定；本地推理在进程内执行，不开端口、不起子进程。
- 分词器需在 Rust 侧实现或引入小依赖；只支持清单声明的类型，不执行模型包内脚本。
- 本地模型包由内置清单固定，不支持用户自带 ONNX。
- 本地模型无请求模板与响应路径；配置档引用 `packId + version + dim（若支持 MRL）+ 指令（若 `instructionAware`）`。

### 3.6 配置档（Profile）与本地存取

应用级数据库 `imagin.db` 新增（示意）：

```sql
CREATE TABLE IF NOT EXISTS embedding_profiles (
  id TEXT PRIMARY KEY,              -- UUID
  kind TEXT NOT NULL,               -- 'remote' | 'local'
  name TEXT NOT NULL,
  space_key TEXT NOT NULL,
  config_json TEXT NOT NULL,        -- 完整快照：模板或本地包信息、model、dim、指令、预处理、响应路径
  consent_host TEXT,                -- 用户已确认隐私风险的主机；与当前配置主机不一致时必须重新确认才能启动作业/查询
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS rerank_profiles (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  config_json TEXT NOT NULL,        -- 精排模板快照
  consent_host TEXT,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS saved_templates (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL,               -- 'embedding' | 'rerank'
  name TEXT NOT NULL,
  template_json TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
```

- **API Key** 存系统钥匙串（`keyring` crate）：服务名 `com.bugji.imagin`，账号 `embedding-profile.<id>` / `rerank-profile.<id>`。`config_json` 只保留 `{api_key}` 占位符，绝不含渲染后的密钥。钥匙串不可用时只提供「仅本次会话内存保存」，明确告知重启后需重填，绝不退化为明文落库。
- 接口只向前端返回 `hasApiKey: boolean`，不返回密钥本身；保存新 Key 为覆盖写，清除 Key 即删除钥匙串条目。
- 修改配置档时若 `spaceKey` 变化：保存后视为新空间，提示旧空间仍有 N 张向量并可稍后清理；旧向量不删除。
- 删除配置档：若是当前激活项则先回退到「未选择」并关闭语义搜索；不删除任何根目录的向量（在旧空间列表中清理）；删除钥匙串条目。
- 隐私确认按配置档记录：`consent_host` 保存用户勾选确认时的主机；主机变化（包括端口/协议变化）必须重新确认。

---

## 4. 向量缓存（每个根目录的 `cache.db`）

与 OCR 相同：**只有嵌入任务会创建/迁移这些表和触发器**；普通扫描、列表与搜索只读，缺表即视为「该根没有向量」并安全降级。

```sql
-- 成功结果；vector 为 L2 归一化后的紧凑编码
CREATE TABLE IF NOT EXISTS embedding_vectors (
  space_key TEXT NOT NULL,
  rel TEXT NOT NULL,
  dim INTEGER NOT NULL,
  codec TEXT NOT NULL,              -- 'f16'（默认）| 'f32'（可选）| 'i8'（后续）
  vector BLOB NOT NULL,             -- 小端；长度 = dim * codec 字节数
  created_at INTEGER NOT NULL,
  PRIMARY KEY (space_key, rel)
);
CREATE INDEX IF NOT EXISTS idx_embedding_vectors_rel ON embedding_vectors(rel);

-- 最近一次尝试；成功项与成功向量共存（用于失败隔离与旧结果保留）
CREATE TABLE IF NOT EXISTS embedding_attempts (
  space_key TEXT NOT NULL,
  rel TEXT NOT NULL,
  state TEXT NOT NULL,              -- 'ok' | 'failed'
  error TEXT,                       -- 失败原因，截断到 300 字符
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (space_key, rel)
);

CREATE TRIGGER IF NOT EXISTS embedding_removed AFTER DELETE ON files BEGIN
  DELETE FROM embedding_vectors WHERE rel=OLD.rel;
  DELETE FROM embedding_attempts WHERE rel=OLD.rel;
END;
CREATE TRIGGER IF NOT EXISTS embedding_changed AFTER UPDATE OF size,mtime_ns ON files
WHEN NEW.size != OLD.size OR NEW.mtime_ns != OLD.mtime_ns BEGIN
  DELETE FROM embedding_vectors WHERE rel=OLD.rel;
  DELETE FROM embedding_attempts WHERE rel=OLD.rel;
END;
```

- 编码：默认 `f16`（`half` 或手写转换），相对 f32 体积减半、相似度损失可忽略；`dim` 上限 8192，解码后长度与 dim 不符视为损坏并忽略该行（记日志）。将来可加 `i8` + 每向量 scale；首版不做。
- 失效：更新索引发现内容变化或删除时由触发器同步清理所有空间的向量与尝试记录；不依赖任务逻辑逐表删除。
- 「重建缩略图缓存」（`rebuild`，内容未变）不触碰向量表；「更新索引」内容未变也不触碰。
- 「清理缓存」（`clean`）：沿用「仅明确不存在才删除」策略；额外清理没有对应 `files` 行的孤儿向量/尝试行。
- 扫描不完整或文件不可访问：保守保留已有向量。
- 清除向量：按根目录 + 指定 `spaceKey` 删除两表中该空间的行；当该根不再有任何空间的行时，可连同触发器与两张表一起删除（等同 OCR 的清除行为），下次嵌入任务重新建表。
- 迁移与只读打开不允许写入（与 OCR 相同：`ensure_schema` 只在任务写连接中调用）。
- 隐私备注：向量是原图的衍生物；`cache.db` 随文件夹同步/共享时向量也会被带走。README 与设置页应像 OCR 一样说明，并提供按空间清除入口。

统计（设置页与覆盖提示使用）：

- 每根 × 每空间：`ok`（向量行数，连接 `files` 排除陈旧）、`failed`、`pending`（`files` 中该空间无成功向量且无 `failed` 尝试）、`total`（`files` 总数）。
- 把「存在向量但不在当前激活空间」的统计为「旧空间」。

---

## 5. 嵌入任务

### 5.1 任务模式

`CacheJobMode` 新增：

- `embed`：增量建立向量。待处理 = 该空间下没有成功向量、且没有 `failed` 尝试（同空间同参数）的图片；`ok` 但空间不匹配的由新空间自然视为待处理。
- `embed-rebuild`：强制重嵌当前索引中的全部图片（先清除该空间的失败尝试记录，使失败项重试；保留旧向量直到被新结果替换）。
- `embed-clear`：按空间清除向量与尝试记录（可同时删除表/触发器）。

任务参数：沿用 `rootId + mode`，新增可选 `spaceKey`（缺省为当前激活配置档对应的空间；清除旧空间时由前端传入，后端校验其为该根已存在的空间或不存在的空空间）。

### 5.2 前置校验与跳过

1. 读取目标配置档并重新计算/校验 `spaceKey` 与配置一致；配置不存在或已删除则任务启动失败。
2. 远端：`consent_host` 与当前主机一致，否则返回 `embeddingConsentRequired`；钥匙串可读取到非空 Key（模板若未引用 `{api_key}` 可不要求 Key）。
3. 本地：模型包已安装且校验通过（仅在确实有待处理项后加载模型，避免空跑时无谓加载/校验；可先做一次轻量文件存在检查）。
4. `needs_work` 为 false 时直接完成，不发起任何网络请求或模型加载。
5. 任务运行期间用户不得删除/修改当前配置档（后端以配置快照运行；若用户仍修改了，任务使用启动时快照完成，结果写入启动时的 `spaceKey`，不会污染新空间）。

### 5.3 单张流程

1. 从 `files` 取 `rel` 与指纹（`size`、`mtime_ns`）。
2. 读取并解码原图：沿用现有异常尺寸/像素上限、EXIF 方向、透明合成白底、GIF 取首帧；解码失败记为该项失败（错误分类同缩略图/OCR）。
3. 预处理（两个模式独立）：
   - 远端：长边缩到不超过配置 `maxSide`（默认 768，范围 224–2048；小于则保持不放大），重新编码为指定格式（默认 JPEG 质量 85，范围 60–95；不携带 EXIF/ICC 等元数据，天然去除 GPS/拍摄信息），再生成 base64 与 data URL。上传体积上限 8 MiB，超出按失败处理（正常不会达到）。
   - 本地：按模型包声明的预处理生成张量（缩放/裁剪/均值方差/插值）；不经过 JPEG 重编码。
4. 请求向量：
   - 远端：用 `imageBody` 渲染请求，发往模板 URL；响应按 `embeddingPath` 取向量并校验。
   - 本地：图片编码器推理。
5. 客户端 L2 归一化，转换为存储编码。
6. 写库（批事务，每批 16 张或约 200ms，沿用 OCR 写法）：
   - 成功：核对 `files` 中该 `rel` 的 `size`、`mtime_ns` 与读取时一致（不一致则跳过，说明索引已变，触发器已清旧数据）；upsert 向量行与 `attempts(state='ok')`。
   - 失败：若该 `rel` 原有该空间的旧向量（例如重建时失败），**保留旧向量**（与 OCR「失败保留旧结果」一致）；写 `attempts(state='failed', error)`。若指纹已变触发器已清空，则无旧向量可留。
   - 写库不占用网络/推理期间的数据库事务。

### 5.4 并发、重试与错误分级

- 并发：远端默认 2（1–8，设置项 `embeddingConcurrency`），复用连接池；本地默认 `min(2, CPU 核数)`（1–4）。取消只在项目之间检查，在途请求允许完成但不写库（或完成当前批次后再停）。
- 远端重试：网络错误、超时、HTTP 429、5xx 自动重试最多 2 次，指数退避（1s/2s；429 存在 `Retry-After` 时遵守，最长等待 30s）。
- **任务级致命错误**：401/403、404、模板渲染失败、响应格式/路径错误、维度不一致、连接失败且重试耗尽（首个请求即失败，视为配置或网络不可用）、本地模型加载失败。致命错误**立即终止任务**，不把未处理图片标记为 `failed`，返回可读错误；已提交批次保留。理由同 OCR「模型加载失败不写 failed」。
- **单项错误**：图片解码失败、单张 HTTP 400/413/415/422（在非探针请求上出现且响应体为具体如「图片损坏」类提示）、单张重试耗尽。记为该图片失败并继续。
  - 说明：首次请求若因模板/图片字段格式导致 400，可能所有图片都会失败；为防 10k 张全标 failed，任务开始时先探测第一张：若第一张返回 4xx 且响应表明请求结构错误（无法区分时保守处理），把前 3 张连续同因失败或首个 400/422 视为任务级错误并终止，交由用户修模板。设计倾向：**任何来自 HTTP 4xx（除 408/429）的首次失败都先终止任务并展示响应片段**，不轻易批量标 failed；仅解码错误与明确单图错误计单项失败。
- 每张成功/失败后按批次更新进度；`JobProgress` 复用「已处理 / 总数 / 成功 / 失败」，UI 文案按模式变化。

### 5.5 任务与既有系统集成

- 复用 `JobManager` 全局单任务、取消、panic 兜底与进度弹层；前端通过 `job` store 排队。
- 完成后发事件 `embedding-index-changed { rootId, spaceKey }`（清空/重建/增量同理）。搜索若正处于语义模式，收到事件后按当前查询重跑一次（有防抖/代际保护，不刷新普通图库列表）；设置页刷新覆盖率统计与旧空间列表。
- 「更新索引后自动补全向量」设置 `embeddingAutoAfterUpdate`（默认 false）：由前端在 `update` 任务成功且扫描完整完成后，按 OCR 的方式自动入队一次 `embed`（仅当语义搜索总开关开启、有激活配置且为本地或已确认远端配置）。
- 远端与本地嵌入任务与全局单任务一致，不另开并发任务；但模型下载独立于 `JobManager`（与 OCR 一致）。

---

## 6. 语义搜索与精排

### 6.1 搜索入口与模式

- 搜索框增加模式切换：「关键词」（默认，现有文件名 + OCR 搜索，行为完全不变）与「语义」。
- 选择「语义」后回车触发语义搜索；输入 `*` 或 `?` 时仍按现有规则只走文件名搜索（在语义模式下给出轻提示或自动切回关键词结果，实现时二选一并写入文案）。空查询不请求。
- 语义结果复用现有搜索视图与卡片；卡片显示相似度指示（相对分数条或两位小数分数，不伪造百分比），灯箱信息面板可显示「相似度 / 向量配置名称」。
- 语义模式需要已启用 `embeddingEnabled` 且选择了激活配置档；禁用/未配置时，模式切换器旁给一行提示并可跳转设置页。

### 6.2 查询流程（召回）

命令 `search_semantic(query)`：

1. 校验语义搜索可用（开关、激活配置、隐私确认、本地模型已安装）；不可用返回明确错误码，前端提示而非静默显示空结果。
2. 取查询向量：
   - 内存 LRU 缓存 `(spaceKey, query)` → 向量（容量约 128），命中直接复用。
   - 远端：`textBody` 渲染；单次请求，超时默认 15s（不自动重试，或仅网络错误重试 1 次以改善体验）；401/格式错误等直接返回可读错误。
   - 本地：文本编码器推理。
   - 查询向量同样校验维度、归一化。
3. 跨所有可用根目录加载激活空间的向量并打分（忽略文件夹选择，与现有跨根搜索一致；离线根跳过）：
   - 每个根用量子化的内存缓存矩阵：键 `(rootId, indexGeneration, spaceKey)`；`indexGeneration` 是 `AppState` 中每次该根任何缓存任务提交、清理、移除、重新检测路径时自增的计数。缓存命中后查询不读 SQLite 向量行。
   - 未命中时只读打开 `cache.db`：`SELECT v.rel, v.dim, v.codec, v.vector FROM embedding_vectors v JOIN files f ON f.rel=v.rel WHERE v.space_key=?`，校验 dim/codec 后解码为 `f32` 归一化矩阵；无表/无行则记为空集（不报错）。加载失败跳过该根并记录日志。
   - 内存上限（默认 512 MB，开发者选项可调）：按根 LRU 淘汰，单根超限则本次改为流式逐批读取 SQLite 计算点积（不缓存）。
   - 内存缓存失效还须覆盖：根被移除、路径重新检测、配置档删除（空间不再使用则释放）。
4. 相似度为归一化向量的点积（=余弦）；rayon 并行；用大小为 K 的最小堆取 top-K（不排序全量）。过滤 `score >= minSimilarity`（配置档字段；预设给经 M0 标定的默认值，默认保守低阈值，设置页可调，0 表示不过滤）。并列时按 `rootId` 升序、`rel` 升序稳定排序。
5. 用 top-K 的 `(rootId, rel)` 回查 `files` 组装 `ImageItem`；查不到的行跳过（已被索引更新删除）。
6. 返回：

```rust
struct SemanticResult {
    items: Vec<SemanticHit>,   // ImageItem + score: f32 + rootId
    space_key: String,
    profile_name: String,
    coverage: SemanticCoverage, // total / embedded / pending / failed，跨根汇总 + 未嵌入列表入口
}
```

- 结果上限 `semanticTopK`（默认 60，范围 10–200）。覆盖不足时（存在未嵌入、失败或旧空间图片）在结果顶部显示非侵入提示：「还有 N 张图片未建立向量 · 去设置」，并附「用当前配置重新建立」快捷入口。
- 页面保持状态：查询、结果、分数、coverage 由 `library` store 持有；新查询递增代际，丢弃迟到的旧结果。

### 6.3 精排（可选第二阶段）

精排配置独立于嵌入配置（可本地嵌入 + 远端精排混搭，或同一服务）。触发方式由设置 `rerankMode` 控制：

- `off`（默认）：不出现精排入口。
- `manual`：结果头部显示「精排当前结果」按钮，用户点击后触发。
- `auto`：召回完成并渲染后，前端自动发起精排（对同一查询只精排一次；新查询取消旧精排）。

流程命令 `rerank_semantic(query, candidates)`：

1. `candidates` 为召回 top-K 中的前 `rerankTopK`（默认 30，范围 5–50）个 `(rootId, rel)`；后端校验每个根存在、路径合法（复用 `resolve_image_path`）、候选数量不超过上限。
2. 校验精排配置与隐私确认；Key 不落日志。
3. 对每个候选重新解码并预处理（长边 ≤ 配置 `maxSide`，默认 512；JPEG 重编码；去除元数据），渲染 `documentTemplate` 并拼入 `{documents}` 生成请求体；`{query}` 为原始查询文本，`{instruction}` 取配置。
4. 超时默认 20s；不自动重试（用户可再次点击）；失败时**保留召回顺序**，展示非阻塞提示（例如「精排失败：…，当前显示未精排结果」）。
5. 解析分数与下标映射（见 3.2）；`scoreTransform` 后按分数降序，分数相同按召回顺序；返回重排后的候选项与分数，前端替换展示，并标注「已精排」。仅精排候选集合内重排，不新增召回之外的图片（未精排的召回项保留在其后还是丢弃：保留在精排项之后、原召回顺序，避免结果数量骤减）。
6. 新查询或切换模式时丢弃迟到的精排响应（前端代际保护 + 后端请求尽力取消）。
7. 精排请求逐张重读原图，不写任何缓存；查询与图片都会再次发送到远端（隐私提示需说明）。

### 6.4 降级与边界

- 语义查询向量失败：显示错误状态（错误信息 + 重试 + 「改用关键词搜索」），不展示陈旧结果。
- 向量表缺失/为空：返回空结果 + 覆盖提示（`total` 张未建立向量）；不视为错误。
- 当前激活配置对应的空间在某根只有部分向量：正常搜索已嵌入子集并显示覆盖提示。
- 远端查询在搜索时断网：错误提示；关键词搜索不受影响。
- 旧配置空间的向量绝不参与当前配置的搜索。

---

## 7. 设置、前端与状态归属

### 7.1 新增设置项（`imagin.db.settings`）

| 键 | 默认 | 说明 |
| --- | --- | --- |
| `embeddingEnabled` | `false` | 语义搜图总开关 |
| `embeddingProfileId` | `""` | 当前激活的嵌入配置档 |
| `embeddingAutoAfterUpdate` | `false` | 更新索引后自动补全向量（扫描完整时由前端入队） |
| `embeddingConcurrency` | `2` | 嵌入任务并发（远端 1–8，本地 1–4） |
| `rerankProfileId` | `""` | 精排配置档（空 = 不使用） |
| `rerankMode` | `"off"` | `off` / `manual` / `auto` |
| `rerankTopK` | `30` | 精排候选数量（5–50） |
| `semanticTopK` | `60` | 语义搜索返回上限（10–200） |
| `semanticMode` | `false` | 搜索框上次使用的模式（会话/持久均可，默认关键词） |

配置档字段（`config_json` 内，随配置档存）：`minSimilarity`、`maxSide`、`format`、`quality`、`dim`、`queryInstruction`、`docInstruction`、`model`、模板请求/响应快照；本地为模型包 id/版本等。开发者选项可加向量内存缓存上限（默认 512 MB）等。

### 7.2 设置页 `EmbeddingPage.vue`

导航放在「图库管理」分组 OCR 之后，标签建议「AI 语义搜图」，设置搜索加入关键词（语义、向量、文搜图、embedding、rerank、API、模型等）。页面内容：

1. **总开关与当前配置**：启用开关、当前嵌入配置选择器、当前覆盖率摘要。
2. **嵌入配置**（卡片列表）：
   - 内置预设卡片：名称、提供方、模型、支持图片标记、体积/费用提示链接、隐私标识（本地/远端）、「使用此预设」（填 API Key 即可保存为配置档）。
   - 本地模型包卡片：体积、版本、许可证、下载/取消/卸载（进度全局可见，离开页面仍保留）、测试按钮。
   - 已有配置档：名称、类型、模型、当前空间覆盖率、旧空间数量、「测试」「编辑」「设为当前」「删除」。
   - 「新建自定义配置」：来源可选预设或空白；高级区域（默认折叠）为 URL、请求头键值列表、`imageBody` / `textBody` 文本框、响应路径输入框（精排类似，含 `documentTemplate`、结果路径、下标/顺序、分数变换）；「校验并保存」「测试」；「另存为我的模板」。
   - API Key 输入框：密码型，仅显示「已保存 / 未设置」，可替换或清除；提示存在系统钥匙串。
   - 指令、维度、`minSimilarity`、图片缩放边/格式/质量可编辑；说明修改这些会生成新向量空间并需重新建立向量。
3. **隐私确认**：远端配置在首次保存/启用前必须勾选「我了解启用后会把所选图片与搜索文本发送到 `<host>`」，并展示将上传的数据说明（缩放重编码的图片、去除 EXIF、查询文本、按配置可能含密钥的请求）；主机变化重新确认。本地配置显示「除下载模型外不联网」。
4. **向量任务与清理**：每个可用根目录显示「已建立 / 总数 / 失败 / 待处理」；按钮「建立向量」「重新嵌入全部」「清除当前空间向量」；旧空间列表（空间标识、模型/配置名称、张数）与「清除」；自动补全开关与并发数；清除不影响缩略图与 OCR。
5. **精排配置**：配置档列表与新建（同嵌入配置的模板编辑形式）、`rerankMode`、`rerankTopK`、候选数量与隐私说明（精排会再次上传候选图片）。
6. **风险与说明区块**：远端模式隐私/费用/频率限制提示、本地模式离线优势、向量缓存随 `.imagin_cache` 同步的说明、API Key 存储位置说明。

### 7.3 前端状态与协调

- 新增 `stores/embedding.ts`：拥有配置档列表、预设/本地包状态、下载进度、API Key 是否已设置、设置项（`embeddingEnabled` 等用现有 `useSetting`）、覆盖率统计；提供刷新与保存/测试/删除配置的 action；监听模型下载事件。
- `stores/library.ts`：拥有搜索模式、查询、语义结果与代际、精排状态与代际、coverage；提供 `runSemanticSearch`、`rerankCurrent`、`exitSemanticOrRefresh` 等公开 action；接收 `embedding-index-changed` 后若处于语义模式按当前查询刷新。
- `stores/job.ts`：增加 `embed` / `embed-rebuild` / `embed-clear` 的模式标签与完成/取消文案；嵌入任务入队仍由 `job` 负责。
- 跨 store 流程沿用 `coordinator.ts` 显式编排（如配置切换后刷新搜索、自动补全入队）；同步更新 `docs/state-ownership.md`（新增 `stores/embedding.ts` 行与协调规则）。
- README 更新功能说明、数据与缓存、隐私提示，并移除「不包含语义搜索」的已知限制表述；`docs/architecture.md` 新增「向量与语义搜索」小节。

---

## 8. 后端命令与事件

命令（`AppError` 错误码，中文文案在前端 i18n；此处只列行为）：

| 命令 | 作用 |
| --- | --- |
| `list_embedding_catalog` | 返回内置嵌入/精排预设（含是否已验证、是否支持图片）、本地模型包及安装状态、我的模板列表 |
| `save_embedding_profile(input)` | 校验模板并保存配置档（新建/编辑）；返回 `spaceKey` 变化提示；不接收或回传密钥明文 |
| `delete_embedding_profile(id)` | 删除配置档与钥匙串条目，清激活状态 |
| `set_embedding_api_key(profileId, key)` / `clear_embedding_api_key(profileId)` | 写入/清除系统钥匙串 |
| `test_embedding_profile(input, apiKey?)` | 用探针图/文本执行一次真实调用（或本地推理），返回维度/耗时/可读错误；用于保存前测试 |
| `confirm_embedding_consent(profileId)` | 记录当前配置主机的隐私确认（保存时也可携带确认标志） |
| `download_embedding_model(packId)` / `cancel_embedding_model_download()` / `remove_embedding_model(packId)` | 本地模型包管理（与 OCR 同模式，单一下载任务） |
| `embedding_stats()` | 各根 × 各空间的覆盖统计与旧空间列表 |
| 精排对应的 `save_rerank_profile` / `delete_rerank_profile` / `set_rerank_api_key` / `clear_rerank_api_key` / `test_rerank_profile` / `confirm_rerank_consent` | 同上 |
| `search_semantic(query)` | 查询向量 + 跨根召回，返回 `SemanticResult` |
| `rerank_semantic(query, candidates)` | 对候选重排，返回重排结果与分数 |

事件：

- `embedding-model-progress { packId, phase, fileIndex, fileCount, downloadedBytes, totalBytes, error? }`（约 100ms 节流，与 OCR 一致）
- `embedding-models-changed`
- `embedding-index-changed { rootId, spaceKey }`（任务提交/清除后；搜索只按需刷新语义结果）

任务入队沿用现有 `start_cache_job(rootId, mode, spaceKey?)` 或等价命令，返回既有 `RunningJob` 语义。

---

## 9. 错误、安全与隐私

### 9.1 主要错误码（示意）

`invalidEmbeddingTemplate`（含具体原因：未知占位符/JSON 非法/缺少必填占位符）、`embeddingEndpointForbidden`（协议/主机不允许）、`embeddingConsentRequired`、`embeddingApiKeyMissing`、`embeddingKeyringUnavailable`、`embeddingUnauthorized`（401/403）、`embeddingRateLimited`（429）、`embeddingHttpError`（状态码 + 脱敏后的响应片段）、`embeddingTimeout`、`embeddingInvalidResponse`（路径不存在/非数组/非数字/NaN）、`embeddingDimMismatch`、`embeddingModelNotInstalled`、`embeddingModelDownloadFailed`、`embeddingLocalInferenceFailed`、`embeddingUnsupportedImage`、`embeddingDisabled`、`rerankNotConfigured`、`rerankInvalidResponse`（下标缺失/重复/越界）。

### 9.2 模板与远端安全

- **纯数据模板**：不支持任何脚本/表达式/条件；渲染器是纯函数，输入仅为占位符表。
- **单次替换**：防止查询文本、响应内容等把其他占位符（尤其 `{api_key}`）带进渲染结果。
- **密钥**：仅存系统钥匙串；保存后仅返回 `hasApiKey`；错误信息、日志、错误详情、事件负载不得包含密钥。带 `{api_key}` 的 URL 在错误脱敏时替换 query 中对应值；响应体片段截断（200 字符）并脱敏常见 `Bearer ...` / `key=...` 字面量。
- **传输**：默认仅允许 `https://`；`http://` 仅允许回环地址（`localhost`、`127.0.0.1`、`[::1]`），且界面明确警告密钥与本机图片将明文传输；局域网 HTTP 需更高风险的显式确认（默认禁止，作为高级开关）。复用现有 `reqwest` 的系统 TLS 与系统代理配置；不提供跳过证书校验。
- **重定向**：不自动跟随；3xx 直接返回错误并提示填写最终地址（避免跨域转发请求头中的密钥）。
- **限制**：连接超时 5s、总超时（嵌入单次 30s / 查询 15s / 精排 20s，可按配置档微调）、响应体上限 8 MiB、上传单图上限 8 MiB、响应必须为 JSON；错误响应体截断保存；请求头值禁止 CR/LF；URL 占位符强制编码。
- 不使用 HTTP 缓存；不把响应写入日志文件；请求与响应均不进入崩溃报告/通知详情。
- 配置档内存与验证测试只发探针图（程序生成），不读取用户图片。

### 9.3 隐私

- 远端模式：必须按配置档、按主机确认；界面明确「图片与查询会发送到该主机」；向量建立前显示待上传张数；精排每次查询再次上传候选图。示例图片预处理刻意去除 EXIF/GPS 等元数据。
- 本地模式：推理完全本机；仅模型下载联网（固定 HTTPS 来源 + SHA-256 校验）；作为隐私友好的推荐默认体验。
- 向量缓存位于 `.imagin_cache/cache.db`，与原图目录同进退，可能随文件夹同步/共享；设置页与 README 明确说明，并提供按空间清除。清除只删行/表，不保证安全擦除 SQLite 空闲页或外部备份（措辞与 OCR 一致）。
- 查询文本同样发送给远端嵌入/精排服务；不记录查询内容持久化日志。

### 9.4 费用与滥用防护

- 远端嵌入前提示待处理张数与单张大致 token 规模（由模板备注/预设说明提供，不精确估算费用）；不自动批量重嵌旧空间。
- 重试与并发上限见 5.4；429 遵守 `Retry-After`；用户随时可取消。
- 精排仅在手动或明确开启自动时发生；自动精排每查询最多一次。

---

## 10. 测试与验收

### 10.1 Rust 单元测试

- 模板渲染：未知占位符报错、`{{name}}` 字面量、JSON 对象花括号不受影响、JSON 转义（引号/反斜杠/换行/控制字符/非 ASCII）、`{dimensions}` 与 `{documents}` 原始插入、`documentTemplate` 拼接、单次替换不递归（`{text}` 含 `{api_key}` 不泄露）、URL 编码、头 CR/LF 拒绝、头名非法拒绝、样例渲染后 JSON 必须合法、作用域校验（`{query}` 不在嵌入模板等）。
- 路径提取：合法/越界/非数字/非数组、空路径取根、空/负下标拒绝、响应数组/下标映射（`order: input` 与 `index`、缺失/重复/越界）、`sigmoid` 数值稳定。
- 模板校验与预设：内置预设全部通过结构校验并能用样例渲染（CI 不联网）；预设修改不会被已有配置档继承。
- spaceKey：同配置稳定；key/请求头/响应路径变化不影响；host/path/model/dim/指令/预处理/请求体变化会改变；规范化 JSON 字段顺序无关。
- 配置档与钥匙串（注入假密钥存储）：保存/删除/清除、钥匙串不可用降级提示、不落库断言（扫描数据库文件确保密钥未出现）、隐私确认主机变更需重新确认、编辑使 spaceKey 变化时不删旧向量。
- 缓存：旧库只读打开降级不写库；触发器在内容变化/删除时清向量与尝试；`rebuild` 不触碰向量；`clean` 清理孤儿；清除指定空间与删除空表/触发器；指纹复核不匹配时跳过写入；f16 编解码往返精度；损坏 blob 被忽略。
- 嵌入任务（假后端 + 假 HTTP 传输）：成功/取消/批提交/panic 兜底；失败保留旧向量且同空间不自动重试；`rebuild` 重置失败记录；致命错误（401、模板错误、维度不符、连接失败）中止任务且不批量标记 failed；单项失败继续；取消后已完成批次保留；空待处理不加载模型/不发请求。
- 搜索：点积排序与并列稳定、top-K 堆正确性、`minSimilarity` 过滤、coverage 统计、缺表/空空间降级、内存缓存按 generation 失效、超内存上限流式回退、查询 LRU、候选校验拒绝路径穿越、精排失败保留召回顺序与分数映射。
- 远端错误脱敏：错误详情不含 key（含 key 在 URL query 与头部的场景）。

### 10.2 前端检查与测试

- 类型检查、ESLint 覆盖新类型/store/设置页/搜索结果组件。
- `scripts/*.test.mjs` 为纯函数补测试：分数格式化、coverage 提示文案选择、模式切换时通配符行为、精排结果合并顺序、模板错误展示映射。

### 10.3 真实冒烟（手动/忽略测试）

- 通过环境变量提供远端 Key/URL 时执行探针与 2～3 张样图的小批量嵌入/搜索（参考 OCR 的 `--ignored` 模式，CI 不联网）。
- 本地模型包真实推理冒烟与基准（单张耗时、内存）；`bench_cache_queries` 或新增示例补充 10 万条向量暴力检索延迟基线。

### 10.4 验收标准

- 未启用语义搜索时，现有浏览、文件名/OCR 搜索、缩略图任务行为完全不变；应用不发起任何额外网络请求。
- 选择内置预设、仅填写 Key（并勾选隐私确认）后即可运行嵌入任务并完成文搜图；内置模板校验失败率 0；自定义模板可保存、测试、使用，非法模板被明确拒绝且不产生半配置。
- 同一根目录切换模型/参数后旧向量保留但不参与新空间搜索；重新嵌入后可搜索到对应图片；清理旧空间后磁盘体积下降。
- 修改/删除原图并更新索引后，旧向量不再命中；重新建立后恢复。
- 远端 401/超时/断网/格式错误/维度不符、本地模型缺失或损坏、图片损坏均给出可读错误或安全降级，不产生误命中、不批量污染失败记录、不泄露密钥。
- 本地模式无需填写任何 URL/Key 即可完成下载、嵌入与搜索；远端模式在确认隐私风险前无法发送用户图片。
- 取消、退出、崩溃中断后已有结果保留，待处理项可增量续跑。

---

## 11. 实施阶段

1. **M0 技术验证**
   - 实测候选远端预设（硅基流动 Qwen3-VL-Embedding-2B/8B、Qwen3-VL-Reranker-2B/8B，以及自建 vLLM 的 OpenAI 兼容接口），固化字段、样例与 `verifiedAt`；确认 base64 data URL 上传限制、批大小、429 行为与常见错误体。
   - 选 50–100 张真实混合图片对比 2B/8B 召回质量、相似度分布（标定 `minSimilarity` 默认值）、单张耗时/流量与精排收益；据此决定默认预设与 `semanticTopK` 默认值。
   - 本地 ONNX：选定 1 个中文优先 + 1 个英文轻量图文模型包，导出视觉/文本编码器与分词器，验证输出维度与预处理；在 `tract-onnx` 与 `ort` 间做速度/内存/三平台打包基准，确定运行时与依赖。
   - 验证 `keyring` 在三平台（含 Linux 无 secret service）的行为与降级路径。
2. **M1 模板、配置与远端嵌入**
   - `template.rs`、`catalog.rs`、`profile.rs`、`remote.rs`、`preprocess.rs`、`index.rs`、`job.rs`（远端实现）、`search.rs`（召回）、`vector_cache.rs`。
   - 设置页配置档/模板编辑/测试/隐私确认/Key 管理；嵌入任务入队/进度/取消/清理；语义搜索模式与结果展示（不含精排）；覆盖率提示。
   - 全部单元测试与假后端全流程测试；README/architecture/state-ownership 更新。
3. **M2 本地 ONNX 模式**
   - 抽取公共模型包下载/校验/暂存管理（与 OCR 共用或复用其实现）；本地包安装/卸载/进度事件；ONNX 推理与分词器；本地配置档、探针测试、真实冒烟与基准。
4. **M3 精排与完善**
   - 精排模板、配置档、手动/自动精排、失败降级；旧空间清理、向量统计与设置页完善；输出维度/MRL 与 f16 体积优化；可选自定义模板导入导出。
5. **M4 后续可选项（本期列出不实现）**
   - 查询文本与图片向量批量请求模板、关键词 + 语义混合排序、以图搜图入口、OCR/标签混合嵌入、int8/ANN 索引（仅在真实库规模证明必要时）。

---

## 12. 待实现时确认的细节

- 各内置预设的真实请求/响应字段（以 M0 实测为准；未验证的厂商不内置，只在文档/issue 提供示例）：尤其是图片以 data URL 字符串、content parts 还是 base64 字段传入，以及 rerank 的 query/documents 对象结构、返回顺序与分数是否已归一化（是否需 `scoreTransform: sigmoid`）。
- 本地模型包具体选型、导出文件、tokenizer 类型、许可证、文件体积与 SHA-256；`tract-onnx` 与 `ort` 的最终取舍及 CI 打包验证。
- `minSimilarity` 默认值与是否按预设给出；是否需要「分数校准解释」（展示相对排名即可还是必须显示数值）。
- 语义模式下通配符查询的处理（硬性仅文件名，或提示后按关键词搜索）；搜索模式切换的默认值与文案。
- 首版是否允许局域网 HTTP 远端（当前设计为默认禁止 + 高级显式确认）以及相应的风险提示措辞。
- 远端 4xx 导致任务中止的判定细节（首个 4xx 一律中止 vs 区分单图错误），实现时需覆盖假传输测试。
- 本地推理是否允许与嵌入任务外的「测试/探针」并发加载（建议互斥复用同一加载实例，避免重复占用内存）。
- 预设更新提示的展示形式与是否保留「应用新预设并创建新空间」的一键流程。
