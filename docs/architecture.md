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
