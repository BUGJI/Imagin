# 语义搜图（文搜图）设计：可模板化远端 API + 本地 ONNX + 向量缓存

- 状态：M1（远端模板 + 配置版本/授权 + 向量缓存与语义检索）、M2（公共模型包管理 + 本地 ONNX 模型包与推理 + 本地配置档/探针）与 M3（精排 + 自动补图；可选模板导入导出未实现）已实现；M4 后续可选项未实现。内置远端预设与本地模型包仍标记 `verifiedAt: null`，需真实服务/模型验收。第 10 节提供离线可运行的 SQL 与排序验证，不需要模型、密钥或真实图库。
- 范围：为已索引图片建立向量缓存；用自然语言文本跨根目录搜索图片；可选对召回结果做多模态精排
- 与现有功能的关系：文件名搜索与 OCR 文字搜索保持不变；语义搜图是搜索框的独立模式，复用同一套搜索视图与卡片

关键决策摘要：

- 不内置 Ollama / llama.cpp / 独立推理服务；只提供两种运行模式：**远端 HTTP API（请求模板可编辑）** 与 **本地 ONNX 模型包（应用内按需下载）**。
- 远端请求不写死任何厂商协议，统一用 **文本模板 + 占位符替换** 描述 URL、请求头、请求体与响应提取路径；软件内置经过验证的预设模板，多数情况用户只需填 API Key，高级用户可完全自定义。
- 模板只是数据，不执行脚本；占位符**单次替换**、值做 JSON 转义与头部/URL 安全处理；API Key 存系统钥匙串，不写入数据库、不写日志、不回显给界面。
- 向量跟随图库保存在 `.imagin_cache/cache.db`。图片索引和查询缓存分别失效，共用一套图文编码器版本约束。
- 首版检索为内存中的暴力余弦检索，不引入向量数据库；精排（rerank）只发生在查询期，不产生缓存，作为可选的第二阶段。
- 默认不上传。用户按用途和图库授权远端处理，新增图库不继承授权。仅使用本地模型时，除主动下载外不联网。启用远端精排后，搜索框明确显示将发送的内容。

### 第一次使用

1. 搜索框保留「关键词」并增加「按画面搜」。未配置时引导选择本地模型或远端预设、选择图库，显示下载大小或本次待上传的图片数及目标服务。
2. 用户按「开始建立」后可继续浏览，首批提交后即可主动检索。输入「夜里下雨的街道」，显示匹配图片与已覆盖的张数。无匹配与尚未建立索引分开提示。
3. 中断后可继续，个别图片失败可只重试失败项。普通页面提供图库范围、费用与授权、进度、清理。内存、结果上限等统一放入现有「开发者选项」，同时处理图片数（`embeddingConcurrency`）作为普通设置放在「图库与索引」。

---

## 1. 目标与非目标

### 1.1 目标

- 用户无需安装外部程序：本地模式在设置页下载模型包后即可建立向量并搜索。
- 远端支持符合模板约束、接收图文并返回 JSON 向量的服务。先支持已验证的预设，再开放自建服务和自定义模板。
- 模型换代或换服务只改配置，不改代码；同一根目录可同时保留多个向量空间的向量，不因切换模型而丢失或混用。
- 建立向量支持增量更新、取消、失败隔离、清理，行为与缩略图缓存、OCR 缓存一致。
- 搜索：输入自然语言，经激活的配置把查询文本转成向量，返回按相似度排序的图片（top-K + 最低相似度）；可选调用精排模型重排候选。
- 提示并约束安全与隐私风险：明确上传范围、最小化上传数据（去除 EXIF 元数据、缩放重新编码）、密钥安全存储。

### 1.2 非目标

- 不做以图搜图入口（虽然图片向量已存在；后续可作为独立功能）、不做目标检测、人脸识别、图片描述生成。
- 不自动监听磁盘。通过「更新索引」发现新图片。建库与精排只处理已索引、指纹仍匹配的文件。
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
├── profile.rs       # 配置版本、缓存键、授权范围、imagin.db 与钥匙串
├── remote.rs        # HTTP 客户端：embedding / rerank、重试、错误分类、脱敏
├── local/           # 本地模型包管理（复用/抽取 OCR 下载校验逻辑）+ ONNX 推理 + 分词器
├── preprocess.rs    # 原图解码、EXIF、缩放、重编码、base64 / data URL（远端）
├── index.rs         # cache.db 表结构、向量读写、清理、统计
├── vector_cache.rs  # 查询时内存向量缓存 + 暴力检索
├── job.rs           # 嵌入任务（挂到 JobManager）
└── search.rs        # 语义搜索、候选解析、精排编排

Vue 前端
├── stores/embedding.ts                # 配置档、预设、本地模型状态/下载进度、覆盖率统计
├── components/settings/EmbeddingPage.vue                  # 基础设置、配置入口、精排行为、索引与授权
├── components/settings/embedding/EmbeddingManagerDialog.vue  # 低频配置管理：左列表 + 右详情/内联编辑
├── components/settings/embedding/{AddModelChooser,EmbeddingEditorForm,RerankEditorForm}.vue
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

### 2.1 什么时候需要重建图库

一个配置档绑定一对可比较的图文编码器。维度相同并不能证明兼容。后端从配置快照推导三个标识，前端不拼装缓存键。

```text
pairId   = H(后端与部署标识, 模型或模型包修订号, 图文配对版本, 维度, 输出与归一化约定)
imageKey = H(pairId, 图片侧实际指令与请求结构, 解码与预处理版本, 输出选择)
textKey  = H(pairId, 查询侧实际指令与请求结构, 分词与截断版本, 输出选择)
```

`H` 使用带版本与字段名的规范化 JSON 做 SHA-256。固定对象键顺序，保留数组顺序、字符串内容与占位符类型。只计入实际生效的参数，不能把查询词、图片字节、密钥或渲染后的认证头写入标识。内置预设声明影响模型选择的非秘密参数（包括路由、部署版本、语义请求头等）。自定义服务无法保证兼容时按配置隔离，要求指定部署修订号，变更无法判定的路由或输出时保守换代。服务端静默替换同名模型无法靠维度探测，提供手动更新修订号的入口。

| 变更 | 图片表 `image_key` | 查询缓存 `(textKey, query)` |
| --- | --- | --- |
| 调整返回数量、最低分、精排配置或内存预算 | 复用 | 复用 |
| 同一对编码器，仅改查询侧实际指令 | 复用 | 失效 |
| 只改图片缩放、裁剪或 JPEG 质量 | 失效 | 复用 |
| 更换不兼容模型、部署修订号或维度 | 失效 | 失效 |

检索按激活配置的 `imageKey` 选图，用同一快照的 `textKey` 查文本。旧空间可并存、切回和单独清除。换图片空间后须重新确认远端建库范围及张数，禁止借自动补图发起全库重传。缓存能否复用与是否获准发送是两个独立判断。

---

## 3. 配置模型：模板、预设与配置档

### 3.1 远端请求模板

一份模板描述「怎么发请求、怎么取结果」。**嵌入模板**与**精排模板**分开；嵌入模板必须同时提供 `imageBody` 与 `textBody`（不同接口对图片和文本的请求体结构常常不同，例如 content parts 的 `type` 不一样）。

嵌入模板结构（示例值仅示意，内置预设以 M0 实测结果为准）：

```json
{
  "schemaVersion": 1,
  "id": "example-vl-embedding",
  "name": "图文嵌入模板示例（未验证）",
  "modalities": ["text", "image"],
  "model": "example-vl",
  "deploymentRevision": "example-v1",
  "defaults": {
    "dim": 2048,
    "queryInstruction": "",
    "docInstruction": "",
    "maxSide": 768,
    "format": "jpeg",
    "quality": 85
  },
  "request": {
    "url": "https://example.com/v1/embeddings",
    "headers": [
      { "name": "Authorization", "value": "Bearer {api_key}" },
      { "name": "Content-Type", "value": "application/json" }
    ],
    "imageBody": "{\"model\":\"{model}\",\"input\":{\"image\":\"{image_data_url}\"},\"dimensions\":{dimensions},\"encoding_format\":\"float\"}",
    "textBody": "{\"model\":\"{model}\",\"input\":\"{text}\",\"dimensions\":{dimensions},\"encoding_format\":\"float\"}"
  },
  "response": {
    "embeddingPath": "data[0].embedding"
  },
  "docsUrl": "https://example.com/api-docs",
  "verifiedAt": null
}
```

精排模板结构：

```json
{
  "schemaVersion": 1,
  "id": "example-vl-rerank",
  "name": "图文精排模板示例（未验证）",
  "model": "example-vl-reranker",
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
| `{api_key}` | 仅认证请求头 | 文本 | 当前配置绑定的密钥，缺失时停止发送。URL 和请求体中禁用 |
| `{model}` | URL / 请求头 / 请求体 | 文本 | 配置档的模型标识 |
| `{text}` | 仅嵌入 `textBody` | 文本（JSON 字符串内转义） | 搜索查询文本 |
| `{image_base64}` | 嵌入 `imageBody`、精排文档模板 | 文本 | 预处理后图片的纯 base64（不含前缀） |
| `{image_data_url}` | 嵌入 `imageBody`、精排文档模板 | 文本 | `data:image/jpeg;base64,<...>` 形式 |
| `{image_mime}` | 同上 | 文本 | `image/jpeg`（或配置的格式） |
| `{instruction}` | 嵌入两体、精排体 | 文本 | 分别读取 `docInstruction`、`queryInstruction`、精排指令。无占位符时禁用对应编辑项 |
| `{dimensions}` | 嵌入两体 | **原始 JSON** | 配置档的维度数字，如 `2048` |
| `{query}` | 精排体 | 文本（JSON 字符串内转义） | 精排查询文本 |
| `{documents}` | 精排体 | **原始 JSON** | 把每个候选按 `documentTemplate` 渲染后用 `,` 连接 |

渲染规则：

- 在 JSON 请求体中，**文本类占位符**替换为 JSON 字符串转义后的内容（引号、反斜杠、控制字符、`\uXXXX` 等），模板作者写 `"input": "{text}"` 即可，不需要自己加引号或转义。
- **原始 JSON 占位符**（`{dimensions}`、`{documents}`）原样插入，不得放在字符串引号内；放入后整体必须仍是合法 JSON。
- 替换只执行一次。查询里出现 `{api_key}` 时保留原文，不再展开。
- URL 的协议、主机、端口固定，拒绝内嵌用户名密码与片段。模型占位符仅用于路径段或查询参数值，逐值编码并复核最终目标。头值含控制字符则拒绝。
- 请求头 `name` 不允许占位符，且只能是合法 HTTP token 字符。
- 模板作者无法在 URL/头/体中混入未声明的环境变量或本地文件内容；渲染函数只接受上面表中的值。

响应提取路径语法：`a.b[0].c`，空字符串表示根节点本身。路径只允许字母/数字/下划线/点与 `[非负整数]`。

- 嵌入响应：`embeddingPath` 必须取到数字数组；长度必须等于配置档 `dim`，全部有限；否则报「响应维度/解析错误」。服务端可能返回已归一化向量，客户端仍统一做 L2 归一化后再存（零向量报错）。
- 精排响应：`listPath` 取到数组；`scorePath` 在每个元素内取分（或空串表示元素本身是数字）。`order: "index"` 时用 `indexPath` 取文档下标（必须覆盖 `0..n-1` 且不重复）；`order: "input"` 时按返回顺序对应输入顺序。`scoreTransform`: `none` / `sigmoid`（`1/(1+e^-x)`，用于返回 logit 的接口）。

### 3.3 模板校验与「测试」

保存配置档或模板前执行纯本地校验：

1. 占位符白名单与作用域检查（如 `{query}` 不出现在嵌入模板，`imageBody` 至少引用一个图片占位符，`textBody` 引用 `{text}`，精排体引用 `{documents}` 且 `documentTemplate` 引用图片占位符）。
2. 用样例值（图片为 1×1 JPEG 的 base64、查询 `"sample"` 等）渲染 `imageBody`、`textBody`、`body`、`documentTemplate`，分别 `serde_json::from_str` 必须成功；头/URL 安全检查通过。
3. 校验响应路径和认证头。拒绝把密钥占位符放在 URL、请求体或普通头中。拒绝内联认证值，另存模板时只保留占位符。

「测试」按钮（需要联网或加载模型）执行一次真实调用：

- 远端嵌入：用户确认目标后发送程序生成的探针图和样例文本，检查 HTTP 状态、JSON 路径、维度、有限性与非零范数。精排由单独的测试按钮验证分数和下标覆盖。均不读取用户图片。
- 本地：加载模型并完成同样探针，报告耗时。
- 失败展示状态码、字段名或预期与实际维度，禁止回传原始响应片段。
- 连通只标记「接口可用」。预设发布另做语义验收。用授权样图配对，例如同一条街的白天和夜晚，去掉文件名和元数据线索。分别查询两种场景，检查排序是否随查询反转。换编码后再测，排除误把图片字符串当作普通文本。记录模型修订号、请求形状、样图标签与结果，通过后才填 `verifiedAt`。

### 3.4 内置预设目录

- 清单内置在二进制中（`src-tauri/embedding_presets.json`，`include_str!` 加载），结构含 `embeddingPresets`、`rerankPresets`、`localPacks`；后续如需远程刷新再引入签名 HTTPS 清单（不属首版）。
- 远端预设只收录实际通过连通与语义验收的配置。以下为候选，示例模板不代表厂商支持。
  - 硅基流动的[嵌入接口](https://docs.siliconflow.cn/docs/api/embeddings-post)示例使用 `input.image`，[精排接口](https://docs.siliconflow.cn/docs/api/rerank-post)使用图片对象列表。先验证文档列出的 Qwen3-VL 8B，另行确认 2B 的服务可用性、base64 格式、维度与指令支持。
  - 自建 OpenAI 兼容多模态嵌入与精排服务也逐项验证，不按接口名称推断图片支持。
  - 本地模型包：轻量图文嵌入 ONNX 包（中文优先，如 Chinese-CLIP 类；英文如 SigLIP / MobileCLIP 类），具体选型见 M0。
- 部分服务（如纯文本 embedding 服务）不支持图片输入，不得作为文搜图预设；界面选择预设时展示「是否支持图片」。
- 配置档保存完整预设快照。内置预设更新时展示差异及预计重算张数，用户主动应用后再重新计算缓存键并校验授权。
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
    "shortestSide": 224,
    "cropSize": 224,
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

- 推理运行时：M0 在 `tract-onnx`（与现有 OCR 技术栈一致、纯 Rust、无额外原生库）与 `ort`（需处理三平台原生库打包与 CI 体积）之间做基准后选定；本地推理在进程内执行，不开端口、不起子进程。
- 分词器需在 Rust 侧实现或引入小依赖；只支持清单声明的类型，不执行模型包内脚本。
- 本地模型包由内置清单固定，不支持用户自带 ONNX。
- 本地档案使用模型包 ID、版本、输出维度及实际生效的指令。清单固定输入输出名、张量布局和数据类型、分词特殊标记、池化与投影方式。用同一批图文对照导出前后的向量与排序，避免形状正确但输出选错。

### 3.6 配置档（Profile）与本地存取

应用级数据库 `imagin.db` 新增（示意）：

```sql
-- embedding-profiles
CREATE TABLE IF NOT EXISTS embedding_profiles (
  id TEXT PRIMARY KEY,              -- UUID
  kind TEXT NOT NULL,               -- 'remote' | 'local'
  name TEXT NOT NULL,
  revision INTEGER NOT NULL,
  image_key TEXT NOT NULL,
  text_key TEXT NOT NULL,
  config_json TEXT NOT NULL,        -- 不含密钥或授权的配置快照
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS rerank_profiles (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  config_json TEXT NOT NULL,        -- 精排模板快照
  revision INTEGER NOT NULL,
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

CREATE TABLE IF NOT EXISTS embedding_grants (
  purpose TEXT NOT NULL CHECK (purpose IN ('query','build','auto-add','rerank')),
  profile_id TEXT NOT NULL,
  revision INTEGER NOT NULL,
  origin TEXT NOT NULL,             -- 规范化的协议、主机、有效端口
  root_scope TEXT NOT NULL,         -- query 为空，图片使用图库实例标识
  max_items INTEGER,
  CHECK ((purpose='query') = (root_scope='')),
  CHECK (CASE WHEN purpose='rerank' THEN typeof(max_items)='integer' AND max_items BETWEEN 1 AND 50
              ELSE max_items IS NULL END),
  PRIMARY KEY (profile_id, revision, origin, purpose, root_scope)
);

-- 三态验证：endpoint 只代表接口可用，quality 才代表用测试集验证过检索质量。
-- config_hash 汇总端点、模型、部署版本与预设版本；关键配置变化后记录失效。
CREATE TABLE IF NOT EXISTS embedding_verifications (
  profile_id TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('endpoint','quality')),
  state TEXT NOT NULL,
  config_hash TEXT NOT NULL,
  model TEXT NOT NULL,
  deployment_revision TEXT NOT NULL,
  preset_version TEXT NOT NULL,
  verified_at INTEGER NOT NULL,
  summary_json TEXT NOT NULL,
  PRIMARY KEY (profile_id, kind)
);
```

- **API Key** 存系统钥匙串（`keyring` crate）：服务名 `com.bugji.imagin`，账号 `embedding-profile.<id>` / `rerank-profile.<id>`。`config_json` 只保留 `{api_key}` 占位符，绝不含渲染后的密钥。钥匙串不可用时只提供「仅本次会话内存保存」，明确告知重启后需重填，绝不退化为明文落库。
- 接口只向前端返回 `hasApiKey: boolean`，不返回密钥本身；保存新 Key 为覆盖写，清除 Key 即删除钥匙串条目。
- 上传相关配置变更递增 `revision`，撤销旧授权、停止后续发送。名称和展示参数变化不影响发送权限。切换目标服务必须重新绑定密钥，绝不把原有密钥自动带到新地址。
- 按用途独立确认查询文本、建库图片、未来自动补图、精排图文。图库实例标识包含根 ID 和路径绑定版本，移除或改绑后失效。新增图库、另存配置不继承授权。精排授权绑定精排服务。后端按用途查对应配置表及当前版本，不能只检查主机。
- 删除配置时撤销授权、清理钥匙串和内存缓存，取消未发送任务。删除当前嵌入配置后关闭语义搜索。已存向量保留，仍可从图库管理离线清理。

使用后端校验过的当前目标查授权。下列查询只读 `imagin.db`，未命中就停止发送。`query` 使用空图库标识，`rerank` 逐图库检查，不能从一个图库推断另一个图库也已同意。

```sql
-- embedding-grant
SELECT purpose, max_items FROM embedding_grants
WHERE profile_id=:profile AND revision=:revision AND origin=:origin
  AND purpose=:purpose AND root_scope=:scope;
```

---

## 4. 向量缓存（每个根目录的 `cache.db`）

与 OCR 相同：**只有嵌入任务会创建/迁移这些表和触发器**；普通扫描、列表与搜索只读，缺表即视为「该根没有向量」并安全降级。

```sql
-- embedding-cache
-- 成功结果按图片区分空间，向量是 L2 归一化后的紧凑编码
CREATE TABLE IF NOT EXISTS embedding_vectors (
  image_key TEXT NOT NULL,
  rel TEXT NOT NULL,
  dim INTEGER NOT NULL CHECK (dim BETWEEN 1 AND 8192),
  codec TEXT NOT NULL CHECK (codec IN ('f16','f32')),
  vector BLOB NOT NULL CHECK (
    typeof(vector)='blob' AND length(vector)=dim*CASE codec WHEN 'f16' THEN 2 ELSE 4 END
  ),
  created_at INTEGER NOT NULL,
  PRIMARY KEY (image_key, rel)
);
CREATE INDEX IF NOT EXISTS idx_embedding_vectors_rel ON embedding_vectors(rel);

-- 最近一次尝试；成功项与成功向量共存（用于失败隔离与旧结果保留）
CREATE TABLE IF NOT EXISTS embedding_attempts (
  image_key TEXT NOT NULL,
  rel TEXT NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('ok','failed')),
  error_code TEXT,                  -- 仅本地定义的错误码
  error_kind TEXT,                  -- network/server/auth/model-load/image-decode/file-changed/unknown
  error_message TEXT,               -- 已脱敏的短消息，不含 Key、Header 或本地绝对路径
  stage TEXT,                       -- decode/request/response/model/store 等阶段
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (image_key, rel)
);
-- 旧库迁移：ALTER TABLE embedding_attempts ADD COLUMN error_kind TEXT;
--            ADD COLUMN error_message TEXT; ADD COLUMN stage TEXT;
CREATE INDEX IF NOT EXISTS idx_embedding_attempts_rel ON embedding_attempts(rel);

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

- 两张表都需要以 `rel` 开头的索引。更新一张文件要跨所有空间清理，不能指望新库已经具备[跳跃扫描所需的统计](https://www.sqlite.org/optoverview.html#the_skip_scan_optimization)。
- 小端 f16 为候选默认值，保留 f32 基线。解码时校验维度、长度、有限性及非零范数。损坏记录跳过并标记待修复，下次写任务重算，只读搜索不写库。
- 失效：更新索引发现内容变化或删除时由触发器同步清理所有空间的向量与尝试记录；不依赖任务逻辑逐表删除。
- 「重建缩略图缓存」（`rebuild`，内容未变）不触碰向量表；「更新索引」内容未变也不触碰。
- 「清理缓存」（`clean`）：沿用「仅明确不存在才删除」策略；额外清理没有对应 `files` 行的孤儿向量/尝试行。
- 扫描不完整或文件不可访问：保守保留已有向量。
- 清除按图库和 `imageKey` 删除两张表中的对应行，保留其它空间。缺表或已清空视为成功。清空最后一个空间时可在同一事务内先删触发器再删表。
- 迁移与只读打开不允许写入（与 OCR 相同：`ensure_schema` 只在任务写连接中调用）。
- 隐私备注：向量是原图的衍生物；`cache.db` 随文件夹同步/共享时向量也会被带走。README 与设置页应像 OCR 一样说明，并提供按空间清除入口。

### 4.1 覆盖率与任务选图

先按目标空间分类，再按图库汇总。下列查询同时定义增量和重试的选择条件。正式实现统计时在 SQL 内聚合，列表按需读取。只读打开旧库缺表时所有文件均为待处理。

```sql
-- embedding-coverage
SELECT f.rel,
       CASE WHEN v.rel IS NOT NULL THEN 'usable'
            WHEN a.state='failed' THEN 'failed'
            ELSE 'pending' END AS status,
       CASE WHEN v.rel IS NOT NULL AND a.state='failed' THEN 1 ELSE 0 END AS refresh_failed
FROM files AS f
LEFT JOIN embedding_vectors AS v ON v.image_key=:key AND v.rel=f.rel AND v.dim=:dim
LEFT JOIN embedding_attempts AS a ON a.image_key=:key AND a.rel=f.rel;
```

`usable + failed + pending = total`。`refresh_failed` 是可用项的子集，单列「上次刷新失败」，不重复计入失败张数。读取时发现损坏的行从可用中扣除并归入待修复。当前空间以外的向量另列「旧空间」，不计入本次覆盖。

### 4.2 成功与失败共用指纹检查

批事务内先写尝试记录。以下语句影响零行时跳过整个结果，不能继续写向量。成功时在同一事务内 upsert 向量，任一写入失败则回滚。失败时保留同一文件版本原有的可用向量。

```sql
-- embedding-attempt
INSERT INTO embedding_attempts(
  image_key, rel, state, error_code, error_kind, error_message, stage, updated_at
)
SELECT :key, rel, :state, :error, :error_kind, :error_message, :stage, :now
FROM files WHERE rel=:rel AND size=:size AND mtime_ns=:mtime
ON CONFLICT(image_key, rel) DO UPDATE SET
  state=excluded.state, error_code=excluded.error_code,
  error_kind=excluded.error_kind, error_message=excluded.error_message,
  stage=excluded.stage, updated_at=excluded.updated_at;
```

---

## 5. 嵌入任务

### 5.1 任务模式

- `embed` 处理待建立与待修复项，跳过已记录的单图失败。
- `embed-retry` 只处理 `failed` 和 `refresh_failed`，包括上次重建失败但仍有旧结果的图片。
- `embed-rebuild` 用户主动要求全量重建，按选中范围预告张数与费用。逐项替换，保留未完成项的旧向量与尝试记录。
- `embed-clear` 仅需要图库实例与目标 `imageKey`，走本地维护路径。校验图库归属和目标空间，不要求开启语义功能、激活配置、密钥、模型或联网。缺库直接成功，不创建文件。

### 5.2 入队时绑定任务，发送前检查授权

1. 在 [jobQueue.ts](../src/utils/jobQueue.ts) 的 `rootId + mode` 基础上增加不可变目标。建库携带 `rootScope, mode, profileId, revision, imageKey, trigger`，清理仅携带 `rootScope, mode, imageKey`。`trigger` 区分手动与自动，自动任务另带本次更新清单 ID，不得合并不同清单。不附带密钥。只合并目标和操作都相同的重复工作，清理与重建是队列屏障，不跨越。
2. 后端从注册图库解析路径，重新计算目标键。配置被删除、版本不符、图库改绑、语义功能被关闭时中止待执行的建库任务。切换激活配置也不能把已排队的本地任务改投远端。界面提示用户确认新的任务。
3. 先只读计算待处理集合，空集直接结束。非空时才校验本地模型或远端用途授权并加载资源。自动补图必须持有该图库的 `auto-add` 授权，禁止自动补图替代首次建库或整库重建。
4. 每次发送和重试前复核目标、授权与取消状态。撤销后停止新请求，已发出的内容无法收回。旧配置的响应不得写入新空间。

### 5.3 单张流程

1. 从 `files` 取 `rel` 与指纹（`size`、`mtime_ns`）。从已注册图库安全打开原图，在同一文件句柄上核对元数据，限制解码尺寸和像素。
2. 解码并应用 EXIF 方向、透明合成白底、GIF 首帧策略。读取结束与发送前复核指纹和路径绑定。变化时跳过并提示更新索引，不上传、不记单图失败。同大小同时间戳替换仍可能漏检，指纹不等同于内容证明。
3. 预处理（两个模式独立）：
   - 远端：长边缩到不超过配置 `maxSide`（默认 768，范围 224–2048；小于则保持不放大），重新编码为指定格式（默认 JPEG 质量 85，范围 60–95；不携带 EXIF/ICC 等元数据，天然去除 GPS/拍摄信息），再生成 base64 与 data URL。上传体积上限 8 MiB，超出按失败处理（正常不会达到）。
   - 本地：按模型包声明的预处理生成张量（缩放/裁剪/均值方差/插值）；不经过 JPEG 重编码。
4. 请求向量：
   - 远端：用 `imageBody` 渲染请求，发往模板 URL；响应按 `embeddingPath` 取向量并校验。
   - 本地：图片编码器推理。
5. 客户端 L2 归一化，转换为存储编码。
6. 每批 16 张或约 200 ms，按 §4.2 的条件事务提交结果。网络、文件解码与推理不持有数据库事务。只有已提交的结果计入持久进度。

### 5.4 并发、重试与错误分级

- 远端并发默认 2，本地默认最多 2 且受 CPU 和解码预算限制。取消后停止派发，丢弃未提交结果，释放资源，保留已提交批次。
- 网络错误、408、429、5xx 为暂时错误。最多重试两次（1 s、2 s），同一服务共享限流冷却。遇到 `Retry-After` 不提前重试，等待超过 30 s 时提示稍后继续。重试耗尽暂停任务，不把网络故障写成永久单图失败。
- 认证错误、服务不存在、请求模板错误、维度不符、返回值无效、模型加载失败或原因不明的 4xx 终止任务。只报告可操作的本地错误码，未处理项可继续。不得拿整个图库反复探测错误配置。
- 解码失败、单图超过上限、服务明确识别为单图格式错误时才记录 `failed`，继续下一张。整库重建中断时保留原先可用的结果，明确提示未刷新的范围。

### 5.5 任务与既有系统集成

- 复用 `JobManager` 全局单任务、取消、panic 兜底与进度弹层；前端通过 `job` store 排队。
- 按图库与空间记录向量版本。写入提交或文件更新触发清除后使相关缓存失效，普通缩略图和 OCR 写入不影响向量矩阵。任务完成、取消或报错时合并发送已提交变更的 `embedding-index-changed`，仅刷新受影响的覆盖和本地排序。无向量变更的失败也要更新失败计数。刷新不得自动重发远端查询或精排。
- 自动补图默认关闭。仅在 `update` 成功、扫描完整、语义已启用且图库已建库时，按该图库绑定的目标入队。远端只允许发送授权后新增或更新的文件，使用更新产生的增量清单并复核文件版本。缺少可靠清单时提示手动补齐。
- 远端与本地嵌入任务与全局单任务一致，不另开并发任务；但模型下载独立于 `JobManager`（与 OCR 一致）。

---

## 6. 语义搜索与精排

### 6.1 搜索入口与模式

- 搜索框增加模式切换：「关键词」（默认，现有文件名 + OCR 搜索，行为完全不变）与「语义」。
- 「按画面搜」只在回车时提交非空查询，`*` 和 `?` 当普通文本，英文问句不会意外切到文件名匹配。关键词模式保留原有通配符。搜索判重包含模式、配置 ID、版本和查询，同一词切模式须重新搜索。
- 语义结果复用现有搜索视图与卡片；卡片显示相似度指示（相对分数条或两位小数分数，不伪造百分比），灯箱信息面板可显示「相似度 / 向量配置名称」。
- 语义模式需要已启用 `embeddingEnabled` 且选择了激活配置档；禁用/未配置时，模式切换器旁给一行提示并可跳转设置页。

### 6.2 查询流程（召回）

命令 `search_semantic(query)`：

1. 校验开关与配置，固定本次配置快照。只读检查可用图库及目标图片空间。无可用向量时直接返回覆盖提示，不发送查询、不加载模型。跳过离线根，部分读取失败要明确标注。
2. 在内存 LRU 查找 `(textKey, query)`。未命中时，本地用文本编码器，远端先校验查询授权，再用 `textBody` 发一次请求（默认超时 15 s，不自动重试）。校验维度与有限性并归一化。禁用功能或删除配置时释放相关查询与搜索快照。
3. 每个图库按 `(rootScope, imageKey, vectorGeneration, block)` 缓存向量块。根移除或改绑、更新文件、清除空间、提交向量会使对应块失效。先按行数、维度、编码和附加开销做受检预算计算，再分配。全图库共享预算与 LRU，给路径、临时块和并发任务留空间。超限时按 `rel` 顺序分批只读扫描，处理后释放，不能先展开整个图库再回退。避免对装不下的图库循环挤出其它常用块。
4. 缓存未命中时执行下面的只读查询，按 §4 解码。候选方案是 f16 常驻，分块转 f32 累加并校正范数。以未压缩 f32 结果为对照。`minSimilarity = null` 表示不过滤，数值 0 会排除负分。用大小为 K 的堆合并各块，按分数降序、`rootId` 升序、`rel` 二进制升序稳定取前 K。

```sql
-- embedding-recall
SELECT v.rel, v.dim, v.codec, v.vector, f.size, f.mtime_ns
FROM embedding_vectors AS v JOIN files AS f ON f.rel=v.rel
WHERE v.image_key=:key AND v.dim=:dim
ORDER BY v.rel;
```

5. 用命中项回查 `files` 组装 `ImageItem`。发布前复核文件指纹和版本，已失效的结果不得覆盖新查询。后端为本次搜索保留短期内存快照，含窗口、查询、配置版本、精排目标、候选顺序与指纹。返回不透明的 `searchId`。切模式、新查询、授权撤销、图库变化或超时后释放。

**预算示例**　单根 100,000 张 × 2,048 维，f32 本体约 781.25 MiB，f16 约 390.63 MiB。512 MiB 最多装下 65,536 条这样的 f32 向量，尚未计算元数据。调大预算是可选项，默认配置也必须支持大图库。

```rust
struct SemanticResult {
    items: Vec<SemanticHit>,   // ImageItem + score: f32 + rootId
    image_key: String,
    search_id: Option<String>,
    profile_name: String,
    coverage: SemanticCoverage, // total / usable / pending / failed / refresh_failed
}
```

- 结果顶部提供「还有 N 张未建立 · 继续建立」及「M 张失败 · 只重试失败项」。没有向量时不提供精排。
- 页面保持状态：查询、结果、分数、coverage 由 `library` store 持有；新查询递增代际，丢弃迟到的旧结果。

### 6.3 精排（可选第二阶段）

精排配置独立于嵌入配置（可本地嵌入 + 远端精排混搭，或同一服务）。触发方式由设置 `rerankMode` 控制：

- `off`（默认）：不出现精排入口。
- `manual`：结果头部显示「精排当前结果」按钮，用户点击后触发。
- `auto`：仅对用户主动提交的查询自动发送一次。后端在发送前原子标记该次查询已发起，缓存更新、界面重绘和失败不自动重发。

流程命令 `rerank_semantic(searchId)`

1. 后端只接受当前窗口有效的搜索 ID，从内存快照取原始查询与前 `min(命中数, rerankTopK)` 个候选。拒绝前端自行指定路径、图库、查询词或候选下标。
2. 先验证候选所涉全部图库的精排授权，再将候选列表截断到这些授权上限的最小值。校验路径归属和文件版本。出现未授权图库、被替换文件或过期候选时整批跳过，保留召回顺序并提示原因。未授权时不读取候选原图。
3. 按 §5.3 逐张重读、缩放（默认长边 512）、重编码并移除元数据，用 `documentTemplate` 渲染。对包含 base64 的整个请求同时限制总字节数（建议 16 MiB），构造时逐项检查，超限则回退。发送前再次校验快照和授权。
4. 超时默认 20s；不自动重试（用户可再次点击）；失败时**保留召回顺序**，展示非阻塞提示（例如「精排失败：…，当前显示未精排结果」）。
5. 解析分数与下标映射（见 3.2）；`scoreTransform` 后按分数降序，分数相同按召回顺序；返回重排后的候选项与分数，前端替换展示，并标注「已精排」。仅精排候选集合内重排，不新增召回之外的图片（未精排的召回项保留在其后还是丢弃：保留在精排项之后、原召回顺序，避免结果数量骤减）。
6. 新查询或切换模式时丢弃迟到的精排响应（前端代际保护 + 后端请求尽力取消）。
7. 精排产生的图像字节仅供本次请求使用，不落盘。查询与图片会发送到精排服务，即使向量全部在本地生成。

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
| `embeddingAutoAfterUpdate` | `false` | 只为已绑定的图库补图，受 §5.5 约束 |
| `rerankProfileId` | `""` | 精排配置档（空 = 不使用） |
| `rerankMode` | `"off"` | `off` / `manual` / `auto` |

搜索模式只在会话中保留，启动默认关键词。模型、维度、指令、请求模板、预处理和输出选择随配置档保存。隐私授权按 §3.6 独立管理。

#### 开发者选项 → 语义搜图

| 调节项 | 默认 | 范围和影响 |
| --- | ---: | --- |
| `embeddingMemoryMiB` | 512 | 64–4096 MiB，所有图库共享向量缓存。降低预算时淘汰超额块，超限仍可流式搜索 |
| `semanticTopK` | 60 | 10–200，控制召回结果数 |
| `rerankTopK` | 30 | 5–50，实际最多为召回数和已获准发送的上限 |
| `embeddingQueryCacheSize` | 128 | 0–512，0 禁止缓存查询向量 |
| `minSimilarity` | `0.36` | 随配置档保存，默认 0.36；界面提供关闭（`null`，不过滤）、宽松 0.25、均衡 0.36、严格 0.45 与自定义（−1 至 1，步进 0.01）。仅过滤召回阶段的余弦相似度，不重建向量、不改变授权 |

前四项在 [settings.ts](../src/types/settings.ts) 定义边界，纳入 [DEV_OPTION_KEYS](../src/stores/preferences.ts)。`embeddingConcurrency`（界面名称「同时处理图片数」，默认 2，远端 1–8、本地最多 4，仍受 CPU、解码预算与限流控制）位于「图库与索引」，不纳入 `DEV_OPTION_KEYS`，关闭开发者选项时保留。最低相似度随配置档保存，只影响下次搜索；关闭过滤时将 `minSimilarity` 保存为 `null`，数值 0 仍然有效（排除负分）。前后端都校验数值。修改它不会递增配置版本或撤销授权，也不触发重建或网络请求。关闭开发者选项时恢复默认策略，不改图库选择、模型、授权或已存向量。设置搜索和中英文文案同步覆盖（设置搜索包含「最低相似度 / 分数 / 阈值」别名）。

### 7.2 设置页 `EmbeddingPage.vue` 与配置管理对话框

导航放在「图库管理」分组 OCR 之后，标签建议「AI 语义搜图」，设置搜索加入关键词（语义、向量、文搜图、embedding、rerank、API、模型等）。设置页只保留搜索行为、索引与授权，低频的模型配置集中到 `embedding/EmbeddingManagerDialog.vue`（由页面按钮打开，宽约 1040px，左侧配置列表、右侧详情与内联编辑，避免对话框里再弹对话框）。页面内容：

设置模式（简单 / 高级）切换位于页头右侧；页面顶部固定显示配置状态步骤与「下一步」按钮；全部完成后折叠为一行「已就绪」摘要，不再提供步骤展开，未全部完成时展开只列出未完成步骤。页面按「搜索设置 → 图库与索引 → 精排（可选）→ 隐私与授权」排序：

1. **搜索设置**：启用开关（统一称「启用语义搜图」）、当前嵌入配置选择器（右侧内联「管理配置…」按钮打开配置管理对话框）、远端配置的查询授权开关（不随隐私卡下沉）、验证状态摘要（标签 + 推荐阈值，点击「验证详情」展开验证时间、来源、失效提示、摘要与导入入口）、最低相似度（预设 + 自定义，保存到当前配置；说明只影响下次搜索，不重建向量、不改变授权；简单/高级模式均显示，未选择配置时隐藏）。语义搜索无结果但存在可用向量且门槛开启时，结果区明确提示「没有达到最低相似度的结果」，并提供「降低门槛」「暂时关闭过滤」和「打开设置」入口。
2. **图库向量索引**：全局的「更新索引后自动补图」开关放在卡片顶部；缺少自动补图授权时在卡片顶部保留提醒与跳转。图库列表展示覆盖率、进度与一个主操作（开始建立 / 继续建立 / 只重试失败项）；缺建立授权时在主操作上方显示提示并提供「去授权」定位。按图库的授权开关收进展开行内的「授权」折叠区（简单模式默认展开，高级模式默认折叠，去授权时自动展开并高亮）；索引失败记录默认折叠（标题显示总数，可展开筛选、导出与单条重试）。全量重建、额外的只重试失败项入口、清除空间与旧空间统一收纳在「高级操作与旧空间」折叠区，并显示目标与影响。
3. **精排（可选）**：标题标明可选，位于图库索引之后；将启用与模式合并为一个「精排模式」选择器（关闭 / 手动精排 / 自动精排），选择手动或自动时显示精排配置选择器与「管理精排配置…」按钮，并显示实际候选上限与发送范围；技术参数放在开发者选项。
4. **隐私与授权**：未选择配置时整卡隐藏。顶部显示实际链路与发送范围，如「全程本地」或「本地搜索，远端精排最多 30 张」。按目标服务分组展示精排说明；再给出按图库授权摘要（已授权图库数 / 总数）与缺失时的「去授权」跳转（实际开关保留在图库展开行的「授权」折叠区内，避免重复状态）；底部说明 API Key 存储位置。调高技术参数不增加已授权的单次张数上限。
5. **风险与说明区块**：远端模式隐私/费用/频率限制提示、本地模式离线优势、向量缓存随 `.imagin_cache` 同步的说明、API Key 存储位置说明。

配置管理对话框 `EmbeddingManagerDialog.vue`：

- 左侧按「嵌入配置」「精排配置」分组列出配置档（当前标记、本地安装状态、模型/来源摘要与当前空间覆盖率），各带添加入口；未启用精排时只显示启用提示。
- 右侧为选中配置详情：测试、编辑、设为当前、删除；远端配置的 API Key 内联设置/清除（密码型，仅显示「已保存 / 未设置」，提示存在系统钥匙串，不可用时仅本次会话内存保存）；本地配置提供「管理本地模型包」入口。
- 「添加模型」视图内联复用 `AddModelChooser.vue`：内置远端预设、本地模型包下载/取消/卸载/测试、使用此模型、自定义配置入口。
- 自定义嵌入与精排配置内联复用 `EmbeddingEditorForm.vue` / `RerankEditorForm.vue`：基础信息、预处理与指令、最低相似度、默认折叠的请求与响应模板（URL、请求头键值、`imageBody` / `textBody`、响应路径；精排含 `documentTemplate`、结果路径、下标/顺序、分数变换）、API Key 输入；提供「校验并保存」「测试」与「返回详情」。模板只做占位符替换，保存前本地校验；配置编辑标出「只影响下次查询」或「需重新处理 N 张图片」。

### 7.3 前端状态与协调

- 新增 `stores/embedding.ts`：拥有配置档列表、预设/本地包状态、下载进度、API Key 是否已设置、设置项（`embeddingEnabled` 等用现有 `useSetting`）、覆盖率统计；提供刷新与保存/测试/删除配置的 action；监听模型下载事件。
- `stores/library.ts` 持有模式、查询、结果、精排与覆盖状态。索引事件只能刷新本地结果。没有查询向量时提示用户重新提交。用同一代际检查所有异步返回，防止迟到的关键词、召回和精排结果互相覆盖。
- `stores/job.ts` 管理 `embed`、`embed-retry`、`embed-rebuild`、`embed-clear` 的不可变任务目标，以及相应进度、取消、失败和重试文案。
- 跨 store 流程沿用 `coordinator.ts` 显式编排（如配置切换后刷新搜索、自动补全入队）；同步更新 `docs/state-ownership.md`（新增 `stores/embedding.ts` 行与协调规则）。
- README 更新功能说明、数据与缓存、隐私提示，并移除「不包含语义搜索」的已知限制表述；`docs/architecture.md` 新增「向量与语义搜索」小节。

---

## 8. 后端命令与事件

命令（`AppError` 错误码，中文文案在前端 i18n；此处只列行为）：

| 命令 | 作用 |
| --- | --- |
| `list_embedding_catalog` | 返回内置嵌入/精排预设（含是否已验证、是否支持图片）、本地模型包及安装状态、我的模板列表 |
| `save_embedding_profile(input)` | 校验模板，返回版本、影响范围与预计重算张数，不接收或回传密钥明文 |
| `delete_embedding_profile(id)` | 删除配置档与钥匙串条目，清激活状态 |
| `set_embedding_api_key(profileId, key)` / `clear_embedding_api_key(profileId)` | 写入/清除系统钥匙串 |
| `test_embedding_profile(input, apiKey?)` | 用探针图/文本执行一次真实调用（或本地推理），返回维度/耗时/可读错误；用于保存前测试 |
| `set_embedding_grant(profileId, revision, purpose, rootScope, allow, maxItems?)` | 后端解析并核对实际服务和图库，确认或撤销用途授权。精排要求单次上限 |
| `download_embedding_model(packId)` / `cancel_embedding_model_download()` / `remove_embedding_model(packId)` | 本地模型包管理（与 OCR 同模式，单一下载任务） |
| `embedding_stats()` | 各根 × 各空间的覆盖统计与旧空间列表 |
| 精排对应的 `save_rerank_profile` / `delete_rerank_profile` / `set_rerank_api_key` / `clear_rerank_api_key` / `test_rerank_profile` | 精排授权走统一用途接口 |
| `search_semantic(query)` | 查询向量 + 跨根召回，返回 `SemanticResult` |
| `rerank_semantic(searchId)` | 仅处理后端签发的当前候选快照 |

事件：

- `embedding-model-progress { packId, phase, fileIndex, fileCount, downloadedBytes, totalBytes, error? }`（约 100ms 节流，与 OCR 一致）
- `embedding-models-changed`
- `embedding-index-changed { rootId, imageKey, vectorGeneration }`（合并提交与清除事件，覆盖统计改变也发出通知）

扩展 `start_cache_job` 的请求类型，按 §5.2 对建库与清理做互斥参数校验。普通缓存和 OCR 保持现有调用。运行状态和恢复队列带回原任务目标。

---

## 9. 错误、安全与隐私

### 9.1 主要错误码（示意）

`invalidEmbeddingTemplate`（含具体原因：未知占位符/JSON 非法/缺少必填占位符）、`embeddingEndpointForbidden`（协议/主机不允许）、`embeddingConsentRequired`、`embeddingTargetChanged`、`embeddingSearchExpired`、`embeddingApiKeyMissing`、`embeddingKeyringUnavailable`、`embeddingUnauthorized`（401/403）、`embeddingRateLimited`（429）、`embeddingHttpError`（状态码 + 本地分类）、`embeddingTimeout`、`embeddingInvalidResponse`（路径不存在/非数组/非数字/NaN）、`embeddingDimMismatch`、`embeddingModelNotInstalled`、`embeddingModelDownloadFailed`、`embeddingLocalInferenceFailed`、`embeddingUnsupportedImage`、`embeddingDisabled`、`rerankNotConfigured`、`rerankInvalidResponse`（下标缺失/重复/越界）。

### 9.2 模板与远端安全

- **纯数据模板**：不支持任何脚本/表达式/条件；渲染器是纯函数，输入仅为占位符表。
- **单次替换**：防止查询文本、响应内容等把其他占位符（尤其 `{api_key}`）带进渲染结果。
- **密钥**：仅通过认证头发送，URL 和请求体禁用密钥。钥匙串不可用时见 §3.6。只传递允许的错误码、状态码和数值上下文，禁用原始 URL、响应片段、请求头和查询内容进入缓存、日志、事件和错误详情。[OWASP 对敏感请求信息的建议](https://cheatsheetseries.owasp.org/cheatsheets/REST_Security_Cheat_Sheet.html#sensitive-information-in-http-requests)。
- **传输**：默认仅允许 `https://`；`http://` 仅允许回环地址（`localhost`、`127.0.0.1`、`[::1]`），且界面明确警告密钥与本机图片将明文传输；局域网 HTTP 需更高风险的显式确认（默认禁止，作为高级开关）。复用现有 `reqwest` 的系统 TLS 与系统代理配置；不提供跳过证书校验。
- **重定向**：不自动跟随；3xx 直接返回错误并提示填写最终地址（避免跨域转发请求头中的密钥）。
- **限制**：连接超时 5 s，单图 30 s，查询 15 s，精排 20 s。响应体最多 8 MiB，单图最多 8 MiB，精排另受总请求上限约束，超过时停止构造或读取。响应必须为 JSON。
- 不使用 HTTP 缓存；不把响应写入日志文件；请求与响应均不进入崩溃报告/通知详情。
- 配置档内存与验证测试只发探针图（程序生成），不读取用户图片。

### 9.3 隐私

- 远端处理按 §3.6 确认发送范围。首次建库和全量重建显示目标服务和张数。自动补图只对增量有效。图片重编码去除 EXIF/GPS，画面本身仍可能含私人信息。
- 本地推理全程本机，模型下载使用固定 HTTPS 来源并校验文件。选择远端精排时不得宣传为全程离线。
- 向量缓存位于 `.imagin_cache/cache.db`，与原图目录同进退，可能随文件夹同步/共享；设置页与 README 明确说明，并提供按空间清除。清除只删行/表，不保证安全擦除 SQLite 空闲页或外部备份（措辞与 OCR 一致）。
- 查询文本仅在使用远端查询或精排时发送，不持久化查询日志。

### 9.4 费用与滥用防护

- 远端嵌入前提示待处理张数与单张大致 token 规模（由模板备注/预设说明提供，不精确估算费用）；不自动批量重嵌旧空间。
- 重试与并发上限见 5.4；429 遵守 `Retry-After`；用户随时可取消。
- 精排仅在手动或明确开启自动时发生；自动精排每查询最多一次。

---

## 10. 测试与验收

### 10.1 离线设计验证与后续 Rust 测试

在仓库根目录运行 `node --test scripts/embeddingDesign.test.mjs`（Node 22.18+，无额外依赖）。测试直接读取本文带 `-- embedding-` 标记的 SQL，在内存 SQLite 中验证授权约束、按文件失效、失败保留、条件写入、覆盖率、跨空间隔离和合成向量召回。测试不访问真实图库、不发网络请求。将环境变量 `IMAGIN_EMBED_BENCH` 设为 `1` 可额外运行十万行检查。该检查使用低维占位向量，只测更新触发器和结果正确性，不作为模型或生产检索速度指标。

接入客户端后将以下用例落实到 Rust 模块，文档验证不能代替真实实现测试。

- 模板渲染：未知占位符报错、`{{name}}` 字面量、JSON 对象花括号不受影响、JSON 转义（引号/反斜杠/换行/控制字符/非 ASCII）、`{dimensions}` 与 `{documents}` 原始插入、`documentTemplate` 拼接、单次替换不递归（`{text}` 含 `{api_key}` 不泄露）、URL 编码、头 CR/LF 拒绝、头名非法拒绝、样例渲染后 JSON 必须合法、作用域校验（`{query}` 不在嵌入模板等）。
- 路径提取：合法/越界/非数字/非数组、空路径取根、空/负下标拒绝、响应数组/下标映射（`order: input` 与 `index`、缺失/重复/越界）、`sigmoid` 数值稳定。
- 模板校验与预设：内置预设全部通过结构校验并能用样例渲染（CI 不联网）；预设修改不会被已有配置档继承。
- 缓存键与授权：覆盖 §2.1 的变更矩阵，未使用的指令、对象键顺序与认证值不改变向量。不同部署即使同维度也不混用。更换服务不能沿用旧密钥或授权。
- 配置档与钥匙串：注入假存储，覆盖保存、删除、清除、会话降级、数据库不含密钥、撤销授权、切换目标、未授权新图库。
- 缓存：旧库只读打开降级不写库；触发器在内容变化/删除时清向量与尝试；`rebuild` 不触碰向量；`clean` 清理孤儿；清除指定空间与删除空表/触发器；指纹复核不匹配时跳过写入；f16 编解码往返精度；损坏 blob 被忽略。
- 作业：已有 99,999 张成功、1 张单图失败时重试只发 1 张。先提交一批再取消或 401，覆盖率与下次查询可见已提交结果。入队后切换到云端不能改变原本地任务。429 暂停且不写单图失败。断网、无模型、无配置仍可清理旧空间。
- 搜索：缺表、空库不发请求。覆盖正负分、同分、关闭阈值、跨块 top-K、内存预算缩小和流式回退。仅变更缩略图不重载矩阵。多图库自动精排混入未授权图库时发送 0 张。候选被替换、ID 过期、重复事件和迟到响应均不导致额外发送。
- 错误脱敏：拒绝密钥进入 URL 和请求体，模拟服务端回显认证头，数据库、事件与错误详情都不应包含原始内容。

### 10.2 前端检查与测试

- 类型检查、ESLint 覆盖新类型/store/设置页/搜索结果组件。
- `scripts/*.test.mjs` 覆盖同词切模式、问号、队列去重与清理屏障、覆盖提示与精排分数映射。关闭开发者选项恢复默认值，不扩大授权、不重建、不发送。

### 10.3 真实冒烟（手动/忽略测试）

- 通过环境变量提供远端 Key/URL 时执行探针与 2～3 张样图的小批量嵌入/搜索（参考 OCR 的 `--ignored` 模式，CI 不联网）。
- 本地模型真实推理验证导出前后一致性。对 10 万条 2,048 维向量分别测 f32、f16 分块与只读流式路径。报告硬件、维度、预算、冷启动、热查询 p50/p95、进程峰值内存、相对 f32 的 Top-10 重合率。合成向量性能与真实图片检索质量分开报告。

### 10.4 验收标准

- 未启用语义搜索时，现有浏览、文件名/OCR 搜索、缩略图任务行为完全不变；应用不发起任何额外网络请求。
- 选择内置预设、仅填写 Key（并勾选隐私确认）后即可运行嵌入任务并完成文搜图；内置模板校验失败率 0；自定义模板可保存、测试、使用，非法模板被明确拒绝且不产生半配置。
- 按 §2.1 区分缓存失效范围。旧空间可切回与单独清理，清理后不再命中且空间可复用。关闭[自动压缩](https://www.sqlite.org/pragma.html#pragma_auto_vacuum)时不承诺数据库文件立即变小，物理压缩单独处理。
- 修改/删除原图并更新索引后，旧向量不再命中；重新建立后恢复。
- 远端 401/超时/断网/格式错误/维度不符、本地模型缺失或损坏、图片损坏均给出可读错误或安全降级，不产生误命中、不批量污染失败记录、不泄露密钥。
- 本地模式无需填写任何 URL/Key 即可完成下载、嵌入与搜索；远端模式在确认隐私风险前无法发送用户图片。
- 取消、退出、崩溃中断后已有结果保留，待处理项可增量续跑。

---

## 11. 实施阶段

1. **M0 技术验证**
   - 先验证一个后端，跑通选定图库、确认范围、建库、搜索、单项重试和离线清除。按 §3.3 验证真实模态、指令、维度、图片大小限制、频率限制及错误分类。失败的候选不加入内置预设。
   - 建立 50–100 张可授权使用的混合样图和约 30 条标注中文查询，包含颜色、数量、位置关系、近重复及无匹配。分开调参与验收查询，报告 Recall@10、nDCG@10、无匹配误报率、每张耗时和流量。精排收益以相同候选比较，截图精确文字另与 OCR 对照。
   - 本地 ONNX：选定 1 个中文优先 + 1 个英文轻量图文模型包，导出视觉/文本编码器与分词器，验证输出维度与预处理；在 `tract-onnx` 与 `ort` 间做速度/内存/三平台打包基准，确定运行时与依赖。
   - 验证 `keyring` 在三平台（含 Linux 无 secret service）的行为与降级路径。
2. **M1 首个可用后端与图库操作**
   - 优先落实配置版本、授权、指纹条件写、缓存失效与检索，接入一个实测通过的预设。普通用户用一页完成选图库、建立、重试、清理。技术参数接入开发者选项。
   - 跑通首个后端后再开放通用模板编辑、校验和自建服务，不把编辑模板作为使用前提。
   - 全部单元测试与假后端全流程测试；README/architecture/state-ownership 更新。
3. **M2 本地 ONNX 模式**
   - 抽取公共模型包下载/校验/暂存管理（与 OCR 共用或复用其实现）；本地包安装/卸载/进度事件；ONNX 推理与分词器；本地配置档、探针测试、真实冒烟与基准。
4. **M3 精排与完善**
   - 先支持手动精排，验证上传边界、失败回退与收益后再支持自动模式。按验证结果考虑输出维度与可选模板导入导出。
5. **M4 后续可选项（本期列出不实现）**
   - 查询文本与图片向量批量请求模板、关键词 + 语义混合排序、以图搜图入口、OCR/标签混合嵌入、int8/ANN 索引（仅在真实库规模证明必要时）。

---

## 12. 待实现时确认的细节

- 各内置预设的真实请求/响应字段（以 M0 实测为准；未验证的厂商不内置，只在文档/issue 提供示例）：尤其是图片以 data URL 字符串、content parts 还是 base64 字段传入，以及 rerank 的 query/documents 对象结构、返回顺序与分数是否已归一化（是否需 `scoreTransform: sigmoid`）。
- 本地模型包具体选型、导出文件、tokenizer 类型、许可证、文件体积与 SHA-256；`tract-onnx` 与 `ort` 的最终取舍及 CI 打包验证。
- `minSimilarity` 默认统一为 0.36（新配置档与未填写字段的配置均按 0.36 处理；显式 `null` 表示关闭过滤）。界面提供关闭、宽松 0.25、均衡 0.36、严格 0.45 与自定义（−1 至 1）。该门槛只作用于召回余弦相似度，不套用到精排分数（精排分数可能为 `none` 原始值或 `sigmoid` 0–1，尺度不可比）。界面继续展示两位小数分数并标注为相对排序，不解释为百分比。
- 各平台可用的分块大小及 f16 实际收益，何时转为流式读取。
- 首版是否开放局域网 HTTP（默认禁止），以及各提供方明确可判定为单图失败的错误码。
- 本地推理是否允许与嵌入任务外的「测试/探针」并发加载（建议互斥复用同一加载实例，避免重复占用内存）。
- 预设更新提示的展示形式与是否保留「应用新预设并创建新空间」的一键流程。
