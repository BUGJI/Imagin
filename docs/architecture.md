# 实现细节与运行时约束

本文记录从 [README](../README.md) 拆出的内部实现说明，面向二次开发与问题排查；用户向的功能介绍见 README。

## 缓存目录与数据库

- 缓存写在每个根目录（已添加文件夹）下的 `.imagin_cache/`，原始图片只读不改：

```text
<folder>/
├── .imagin_cache/
│   ├── cache.db                 # SQLite (WAL)：索引、缩略图状态、可选 OCR 文字与索引
│   └── thumbs/
│       └── 风景/山脉.jpg.webp    # 保留相对路径与原文件名，追加 .webp
└── 风景/山脉.jpg
```

- 任务启动与移除缓存前重新核对登记的规范路径。创建缓存和写回缩略图时只补齐缓存子目录，不重建已移走的图库。重新检测路径后，下一次图片请求会重新打开只读索引，避免继续读取旧的 `cache.db`。
- `files` 表记录相对路径、大小、mtime、原始尺寸、`thumb_state`（`pending` / `ok` / `failed`）、缩略图尺寸与体积、错误信息、`updated_at`
- 应用级数据库保存根目录列表、设置、收藏与标签；Windows 路径为 `%APPDATA%\com.bugji.imagin\imagin.db`
- 移除文件夹或删除标签时，主记录和相关收藏、标签、图片关联在同一个 SQLite 事务中删除。主记录删除失败或未命中时，整个事务回滚。
- 入库前检查根目录规范路径。图片与缩略图共用无损的相对路径转换，避免不同路径映射到同一个含替换字符的索引键。遇到无法表示的图片路径时，将扫描标记为不完整，保留未访问的索引。
- 前端 Store 状态归属与跨 Store 协调规则见 [state-ownership.md](state-ownership.md)

## OCR

### 模型与任务

- OCR 和索引更新后的自动识别分别默认关闭。安装时从 PaddlePaddle 的固定版本下载 [检测](https://huggingface.co/PaddlePaddle/PP-OCRv5_mobile_det_onnx) 和 [识别](https://huggingface.co/PaddlePaddle/PP-OCRv5_mobile_rec_onnx) 模型及配置，校验长度与 SHA-256 后将暂存目录重命名为应用数据目录下的 `models/ocr/PP-OCRv5-mobile-v1`。取消下载后需重新下载。卸载只移除模型目录。
- `ocr`、`ocr-rebuild`、`ocr-clear` 复用缓存任务队列。只有索引更新成功且扫描完整时才考虑自动追加增量识别。增量任务先检查是否有待处理记录，无需处理时跳过模型加载。
- `pure-onnx-ocr` 使用 `tract-onnx` 在 CPU 上逐张推理，默认 2 个线程（1–4），按行过滤低置信度文字（默认阈值 50%）。沿用原图解码预算，透明区域合成白底，单张最多保存 20,000 个字符。推理期间不占用数据库写事务，结果分批提交。

### 缓存与检索

- 首次识别才在该根的 `cache.db` 创建 `ocr_docs` 和 `ocr_fts`。前者保存原文、归一化文本、最近成功的参数和最近尝试的参数。参数包括模型版本、引擎版本和置信度阈值。无文字也算成功。失败保留同一源文件的旧结果，相同参数下不会自动反复尝试。重建先重置尝试记录，取消后可增量续跑。
- 识别时校验根路径和文件指纹，写入时复核索引中的大小与纳秒修改时间。更新索引发现文件变化或删除时，触发器同步删除旧文本与搜索索引。清除文字缓存只移除 OCR 表及触发器，不保证安全擦除数据库残留或外部备份。
- 将文本做 NFKC 归一化、转小写并合并空白，每个 Unicode 标量编码成一个 ASCII 词元。使用 [FTS5 无内容表](https://www.sqlite.org/fts5.html#contentless_delete_tables)（`contentless_delete=1`）匹配连续词元，再用归一化文本复核子串。单个汉字、英文片段和数字片段可查，标点与空格保留位置。只有标点的查询、带通配符的查询或 OCR 关闭时沿用文件名搜索。
- 跨根先按全文、整行、行首、子串及命中次数、置信度和长度对文字命中排序，再合并文件名结果，按根 ID 和相对路径去重。缺少 OCR 表时仍可搜索文件名。大量命中时仍需构造和排序完整结果集。

### 手动验证

常规测试不联网下载权重。下面两项按需运行。第一项生成 10 万条合成短文本，校验命中数并报告后端查询耗时。第二项需将 `IMAGIN_OCR_PACK` 指向已安装的模型目录（含 `det`、`rec`），`IMAGIN_OCR_FIXTURE` 指向一张白底黑字 PNG，分三行写「图片文字搜索」「GitHub Imagin」「订单编号 20261228」。测试将样张复制为 `a.png`，识别后用 `文字`、`hub`、`1228` 分别检索。

```sh
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib benchmark_ocr_100k -- --ignored --nocapture
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib real_ocr_roundtrip -- --ignored --nocapture
```

## 向量与语义搜索（M1）

### 模块与数据

- 后端模块位于 `src-tauri/src/embedding/`：`template`（占位符解析、单次替换、JSON/URL/请求头安全、响应路径提取）、`catalog`（`embedding_presets.json` 内置预设）、`profile`（配置档、配置版本、缓存键、授权、钥匙串）、`remote`（HTTP 客户端、超时、限流与错误分级）、`preprocess`（解码、EXIF 方向、透明合成白底、缩放与去元数据重编码）、`index`（`cache.db` 向量表与覆盖统计）、`vector_cache`（有界内存向量缓存与只读召回）、`job`（嵌入任务）和 `search`（查询与召回）。
- 应用级数据库新增 `embedding_profiles`、`rerank_profiles`、`saved_templates` 与 `embedding_grants` 表。API Key 使用 `keyring` 存入系统钥匙串（服务名 `com.bugji.imagin`，账号 `embedding-profile.<id>`）；钥匙串不可用时仅保留进程内会话内存密钥并提示用户，不会写入数据库。
- 每个根的 `cache.db` 仅在嵌入任务执行时创建/迁移 `embedding_vectors` 与 `embedding_attempts` 表及触发器。普通列表与搜索只读打开，缺表视为该根没有向量。向量默认以小端 f16 归一化存储，读取时校验长度、维度、有限值与非零范数，损坏记录跳过并等待任务重算。
- 缓存键由配置快照推导：`pairId` 包含服务 origin、模型、部署修订号、图文配对版本、维度与输出约定；`image_key` / `text_key` 分别只包含对应侧请求结构、实际生效的指令和预处理/查询参数（占位符未使用时忽略该指令）。键中不包含密钥或渲染后的认证头。修改图片预处理只使图片空间失效，修改查询指令只使查询缓存失效。

### 授权与任务

- 授权按用途（`query` / `build` / `auto-add` / `rerank`）与配置版本、服务 origin、图库实例标识（根 ID + 路径哈希）分别存储。查询授权使用空图库标识；建库授权逐图库检查。上传相关配置变更递增 `revision` 并撤销旧授权；切换目标服务会清除旧 API Key。后端在任务入队目标中冻结配置 ID/版本/图片空间，发送与重试前再次核对配置版本、启用开关与授权。
- 嵌入任务复用全局 `JobManager` 与单任务队列：`embed` 处理待建立与损坏修复项，跳过已记录失败项；`embed-retry` 只处理失败及刷新失败项；`embed-rebuild` 逐项覆盖并保留未完成项旧结果；`embed-clear` 仅需图片空间键，不要求启用语义功能、密钥或联网，缺库直接成功。清理最后一个空间时在同一事务内删除两张表与触发器；普通「清理缓存」额外清理没有对应 `files` 行的孤儿向量/尝试行。
- 写入前在批事务内执行指纹条件 upsert，文件已变化/删除时跳过；成功与失败共用同一指纹检查，失败不覆盖已有可用向量。预处理后的图片先去 EXIF/GPS 并限制最长边与编码质量，默认单张上限 8 MiB。远端默认并发 2，暂时错误（网络、408、429、5xx）最多重试两次并遵守 `Retry-After`（等待超过 30 秒则暂停），认证/模板/维度/格式等永久错误终止任务；单图解码或格式错误记录失败后继续。取消后丢弃未提交批次，保留已提交结果。

### 检索与降级

- 语义搜索先只读统计覆盖率；没有任何可用向量时直接返回空结果与覆盖提示，不发送查询文本、不加载密钥。查询向量先查内存 LRU（`embeddingQueryCacheSize`），未命中时在确认查询授权后发送一次 `textBody` 请求（默认超时 15 秒，不自动重试），校验并 L2 归一化。
- 向量缓存按 `(根 ID, image_key, 根代际, 维度)` 存整块解码后的 f32 向量，所有图库共享 `embeddingMemoryMiB` 预算并做 LRU 淘汰；估算超出预算或加载失败时按 `rel` 顺序只读流式扫描并用大小为 K 的堆维护前 K 名。排序为分数降序、根 ID 升序、`rel` 二进制升序；`minSimilarity = null` 不过滤，数值 0 会排除负分，新配置档默认 0.36。门槛只作用于召回阶段（`topK` 截断前），不套用到精排分数；修改门槛不递增配置版本、不撤销授权或重建向量。
- 命中后在同一次只读连接快照中用大小与纳秒修改时间回查 `files` 组装 `ImageItem`，已失效结果不发布。更新索引、清除空间或提交向量后使对应根的向量缓存失效；索引事件只刷新覆盖统计，不自动重发远端查询。语义模式仅在回车时提交非空查询，`*` / `?` 按普通文本处理；查询失败显示错误、重试与切换关键词入口，关键词搜索不受影响。
### 本地 ONNX 模型包（M2）

- 公共下载/校验逻辑抽取到 `src-tauri/src/model_pack.rs`，OCR 与本地嵌入共用：相对路径白名单、仅 HTTPS 固定来源、逐文件大小与 SHA-256 校验、暂存目录下载完成后原子重命名为 `<app_data_dir>/models/embedding/<pack-id>/<version>/`；单一下载任务，取消/失败清理暂存目录。OCR 保持原有状态轮询与错误码；本地嵌入通过 `embedding-model-progress`（约 100ms 节流）与 `embedding-models-changed` 事件通知前端。
- 内置模型包清单位于 `embedding_presets.json` 的 `localPacks`，包含预处理（缩放/裁剪/均值方差/插值）、BERT WordPiece 词表分词配置、视觉/文本 ONNX 文件、输入输出张量名、池化与可选线性投影矩阵、许可证与文件大小/SHA-256。当前内置 Chinese-CLIP ViT-B/16 ONNX 候选包（`verifiedAt: null`，文件信息来自上游 `meta.json`，vocab SHA-256 已核对）。
- `embedding/local/` 实现：`tokenizer.rs`（`bert-vocab`：小写、标点与 CJK 单字切分、WordPiece、`[CLS]/[SEP]` 截断填充与 attention mask）、`engine.rs`（`tract-onnx` 进程内加载视觉/文本编码器，按清单绑定输入输出名、池化与可选投影，L2 归一化并校验有限值/维度）、`mod.rs`（图片预处理张量、探针图、配置快照、下载管理与本地推理实例缓存）。
- 本地配置档 `kind = "local"` 保存内置模型包快照，缓存键由模型包 id/版本/文件 SHA-256/维度、预处理参数、分词器与实际生效的查询指令推导；未使用的指令不改变缓存键或配置版本。保存时要求快照与内置清单完全一致，拒绝用户自带 ONNX。本地任务和搜索不需要远端授权或 API Key，但仍受 `embeddingEnabled`、配置版本、图片指纹与任务目标校验约束；本地推理实例在进程内互斥复用，卸载模型前清空缓存并拒绝正在使用该模型的任务。
- 本地任务按 `embeddingConcurrency` 限制并发（最多 4），解码/预处理失败记为单图失败，模型加载或推理失败终止任务并保留已提交批次；搜索无可用向量时仍先返回覆盖提示，不加载模型。手动真实冒烟与基准需设置 `IMAGIN_EMBED_LOCAL_PACK_DIR` 指向已安装包目录后运行 ignored 测试 `real_local_pack_smoke` / `real_local_pack_benchmark`（例如 `cargo test --manifest-path src-tauri/Cargo.toml --lib real_local_pack_smoke -- --ignored --nocapture`）。
### 精排与自动补图（M3）

- 精排配置独立存储于 `rerank_profiles`（`RerankProfileConfig` 保存模板快照、模型/部署修订号、指令与图片重编码参数），API Key 使用钥匙串账号 `rerank-profile.<id>`；配置上传相关变更递增 `revision`、撤销旧授权并在 origin 变化时清除旧 Key。内置 `rerankPresets` 包含硅基流动 Qwen3-VL 图文精排候选模板（`verifiedAt: null`）。
- `template.rs` 支持精排模板校验与渲染：`{query}` / `{instruction}` 文本 JSON 转义、`{documents}` 原始 JSON 拼接每个 `documentTemplate` 渲染结果，整体请求体限制 16 MiB；响应解析支持 `order: index`（下标必须覆盖 `0..n-1` 且不重复）与 `input`、`scorePath` 为空取元素本身、`scoreTransform: none/sigmoid`，解析失败统一 `rerankInvalidResponse`。
- 语义搜索在召回后由 `EmbeddingRuntime` 保存约 5 分钟的短期搜索快照并返回不透明 `searchId`；新查询、切换模式/配置、撤销授权、索引/图库变化、超时或显式 `clear_semantic_search` 均释放快照。`rerank_semantic(searchId)` 只接受后端签发的当前快照：先验证候选涉及的全部图库的精排授权并按最小 `max_items` 与 `rerankTopK` 截断，再校验路径归属与文件指纹，重新解码/缩放/去元数据后构造请求；授权或版本变化、候选被替换、请求超限或请求失败时整批回退，前端保留召回顺序并显示非阻塞提示。成功时仅重排精排候选项（分数降序、同分保持召回顺序），其余召回项按原顺序保留在其后。
- 精排模式 `off` / `manual` / `auto`：`off` 不显示入口也不发送；`manual` 由结果头部按钮触发；`auto` 仅对用户主动提交的查询自动发送一次，后端在发送前原子标记快照，缓存更新/重绘/失败均不自动重发。测试命令使用程序生成的探针图验证分数与下标覆盖，不读取用户图片。
- 更新索引任务在扫描完整且新增/更新内容变化时生成增量清单（`update_manifests` 表，保留最近 16 个）并在 `JobDone.updateId` 返回。`updateId` 仅用于自动补图：前端在开启 `embeddingAutoAfterUpdate`、语义搜图启用、当前配置就绪且该图库已有可用向量时入队 `trigger=auto` 的 `embed` 任务；远端还要求该图库单独的 `auto-add` 授权，本地不要求授权。后端仅从清单中按指纹挑选待处理项，发送前复核目标、授权与清单；`auto` 任务拒绝 `embed-retry` / `embed-rebuild`，且图库没有可用向量时返回 `embeddingAutoAddUnavailable`，不会替代首次建立或整库重建。

## 图库加载与交互

- 启动时只读取当前图库的收藏。跨库搜索先显示结果，按命中的根目录补齐星标，首次点星与进行中的查询共享请求。收藏列表与网格共享同一份浅层快照，更新时整体替换。
- 瀑布流布局记录取整后的最大卡片高度，滚动时用它确定二分查找的起点。预加载区不抢占可见卡片的 Tab 停靠点。
- 灯箱按原图 URL 复用预载。翻页后保留已切入前台的在途请求，默认最多持有前后各两张和当前一张，关闭时释放。仅当前图片节点能更新加载状态或触发缩略图回退。
- 任务进度、完成和图库变更监听全部注册成功后才启用。初始化失败或界面卸载会释放本轮监听，重试后的新事件优先于迟到的状态查询。

## 索引与缩略图任务

- **增量更新**：只处理新增、尺寸或 mtime 变化、缩略图缺失的图片，并清理已不存在图片的记录与缩略图
- 只校验本轮扫描到、指纹未变且已生成缩略图的记录。在已加载的索引行中记录缺失、损坏或有效状态，无需另存三份路径集合。
- 更新和重建在校验期间与索引事务中检查取消信号。提交前检测到取消时丢弃本轮变更，提交后才删除需要清理的旧缩略图。
- **重建缓存**：按当前设置重新生成并覆盖全部缩略图
- **维护工具**：支持对任意文件夹执行 更新索引 / 重建缓存 / 扫描缓存 / 清理缓存（含孤儿缩略图）
- 扫描缓存和清理缓存都先提交索引，再清理磁盘文件。清理时一次查询相对路径和缩略图可用状态，保留源图状态不明的条目。提交后若取消或删除失败，遗留的孤儿文件可在下次维护时清理。
- 可配置缩略图最大宽度（64–4096，默认 512）、WebP 质量（1–100，默认 80）、解码内存预算（64–16384 MB，默认 1024 MB）；单张解码还受尺寸 / 像素上限保护
- 原图宽度超过阈值时才等比缩小，否则按原尺寸转码为有损 WebP；解码前自动按 EXIF 校正方向
- ICO 选择面积最大的条目解码；GIF 缩略图取首帧，灯箱原图保留完整动画
- 扩展名与内容不符时按文件签名回退识别
- 解码失败或损坏文件标记为 `failed`，不中断任务；增量更新不重试，重建缓存时重试
- 并行解析图片尺寸供瀑布流排版，已变化失败项不会在每轮更新中重复探测
- 缩略图原子写入，任务可取消且保留已完成结果，未处理项下次增量更新继续
- 任务期间显示进度弹窗与遮罩并暂停预览，减少资源争抢；完成后自动刷新
- 实时进度包含扫描发现数、`已处理 / 总数`、成功 / 失败数量与耗时
- 仅当索引或缩略图状态实际变化时才通知前端刷新
- 全局同一时间只运行一个缓存任务（前端本地排队）

## 并行解码与内存预算

- 并行解码按每张图估算峰值内存（像素缓冲区 + 源文件）申请内存预算，超出后排队等待
- 单张超过总预算时独占执行
- 单边超过 65535px 或总像素超过 2 亿的异常尺寸图片会被拒绝并标记失败

## 自定义 `imagin` 协议与缓存头

- 缩略图与原图通过自定义 `imagin` 协议提供，不经过 IPC 传字节；响应带 MIME、`ETag` 与 `304`
- 缩略图 URL 带缩略图版本号（`updated_at`），重建后自动失效
- 原图 URL 带文件 `mtime`（含毫秒内余数）与大小版本
- 两者均使用长期 `immutable` 缓存；源文件变化需执行「更新索引」扫描后才会切换 URL
- 缩略图请求失败时卡片立即降级请求原图；灯箱原图解码失败时改用缓存缩略图并提示
- 前端 URL 版本生成见 `src/utils/imageKey.ts`

## 剪贴板实现与平台差异

- 复制原文件到剪贴板在 Windows 上通过 PowerShell `Set-Clipboard` 实现，Linux 暂不支持
- 复制图片内容（位图）通过 `arboard` 写入系统剪贴板，受源文件大小（≤ 256 MB）、图片解码尺寸 / 像素上限与解码内存预算保护
- 同一时间只允许一个复制任务
- Linux X11 下需由桌面剪贴板管理器接管数据，否则应用释放剪贴板实例后内容可能无法粘贴
- 主要在 Windows（WebView2）验证；Linux WebKitGTK 的虚拟滚动与解码性能尚未实测

## 窗口状态记忆

- 主窗口移动 / 缩放时在内存中跟踪“还原状态”的几何；最大化或全屏时只记录标记，不覆盖还原几何，最小化时忽略事件
- 关闭主窗口、从托盘退出或应用退出时，若 `rememberWindowState`（默认开启）为 true，把位置、尺寸与最大化状态以 JSON 写入 settings 表的 `windowState` 内部键
- 启动时按保存几何恢复，并按当前显示器工作区校验：选取重叠面积最大的显示器，收敛尺寸并把窗口移回工作区内；完全不可见或数据非法时沿用默认居中窗口
- 关闭 `rememberWindowState` 时立即清除已保存的 `windowState`；退出时若该设置为关闭也不会写回

## 更新检测与安装

- 更新方式由 `updateMode` 设置二选一：`release`（默认）跳转 GitHub Release 发布页，`inApp` 使用 Tauri Updater 在应用内下载并安装签名更新包
- 发布页模式走后端命令 `check_for_update`：请求 GitHub API `repos/BUGJI/Imagin/releases/latest`（仅返回已发布、非草稿、非预发布 Release），按 `vX.X.X` 解析 tag 并与 `Cargo.toml` 当前版本做数值比较
- 远端暂无 Release（API 404）视为正常状态，返回 `latestVersion: null` 与仓库 Releases 页链接，不作为错误提示
- 请求带 `User-Agent`、5 秒连接超时与 10 秒总超时；网络失败或非 2xx 响应返回可读错误
- 应用内模式使用 `tauri-plugin-updater` 请求 `https://github.com/BUGJI/Imagin/releases/latest/download/latest.json`，校验公钥后下载安装；Windows 使用 `passive` 安装模式，macOS / Linux 安装后需点击「重启并完成更新」调用 `tauri-plugin-process` 重启
- 应用内检查失败（尚无 `latest.json`、签名/网络/平台不支持等）时自动回退到发布页模式，检测到新版本后显示回退提示；应用内下载或安装失败时保留更新信息，可重试或手动打开发布页
- 自动检查时机由 `updateCheckInterval` 控制：`startup` 仅启动时、`hourly`、`every3h`、`every6h`、`every12h`、`daily`（默认）、`weekly`、`monthly`（按 30 天）
- 启动时若从未成功检查或已超过当前周期则立即检查；未到期则按上次成功检查时间安排定时器。定时周期内成功检查后重新计时，自动检查失败则从失败时刻起等待一个完整周期再重试；仅成功检查写入 `localStorage` 的 `imagin.updateLastCheck`。`setTimeout` 超过 32 位范围的「每月」等长周期按 12 小时分段续接
- 手动检查不受自动检查开关与周期限制；修改检测时机后立即按新周期重新排程，修改更新方式会使进行中的旧检查结果失效并按需重新检查
- 应用内下载/安装进度写入 `updater` store 的 `downloadedBytes` / `totalBytes`，期间阻止新的检查与再次安装
- `open_release_url` 仅允许打开 `https://github.com/BUGJI/Imagin/releases` 下的链接，并通过系统默认浏览器打开
- 打包配置开启 `bundle.createUpdaterArtifacts`；Release workflow 需要 `TAURI_SIGNING_PRIVATE_KEY`（及可选密码）Secret 才能生成签名更新包与 `latest.json`，且草稿 Release 需发布后客户端才能获取更新清单

## 异常与 panic 策略

- 所有构建配置（dev / release）统一使用 unwind 异常策略：缓存任务线程 panic 会被 `catch_unwind` 捕获并转换为失败结果，栈展开自动回滚数据库事务并释放解码预算

## 性能基线与相关文档

- 缓存 SQLite 查询的基准脚本、查询计划与延迟基线见 [cache-query-baseline.md](cache-query-baseline.md)：

  ```powershell
  cargo run --release --manifest-path src-tauri/Cargo.toml --example bench_cache_queries -- --files 50000 --runs 5
  ```

- 生成测试图片的 `gen_samples` 示例、常用命令与开发环境见 [README](../README.md#开发)
