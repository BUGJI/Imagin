# Imagin

[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![CI](https://github.com/BUGJI/Imagin/actions/workflows/ci.yml/badge.svg)](https://github.com/BUGJI/Imagin/actions/workflows/ci.yml)
[![Tauri](https://img.shields.io/badge/Tauri-2.x-24c8db.svg)](https://v2.tauri.app/)
[![Vue](https://img.shields.io/badge/Vue-3.x-42b883.svg)](https://vuejs.org/)
[![Rust](https://img.shields.io/badge/Rust-1.94%2B-dea584.svg)](https://www.rust-lang.org/)

**以视觉探索为核心的本地桌面图片浏览器。** 它把一个或多个图片文件夹变成连续、自由的视觉空间：通过灵活的目录层级、网格与瀑布流布局，你不必带着明确目标，也能轻松浏览自己的图片收藏。有时是在找素材，有时只是想看看有什么新发现——灵感，往往就来自这些不经意的浏览。

<p align="center">
  <a href="docs/screenshots/gallery.webp">
    <img src="docs/screenshots/gallery.webp" alt="Imagin 瀑布流主界面：灵感图库、文件夹树、收藏与标签" width="820" />
  </a>
</p>

<table align="center">
  <tr>
    <td align="center"><a href="docs/screenshots/lightbox.webp"><img src="docs/screenshots/lightbox.webp" alt="灯箱预览与图片信息面板" width="266" /></a></td>
    <td align="center"><a href="docs/screenshots/grid.webp"><img src="docs/screenshots/grid.webp" alt="正方形网格视图" width="266" /></a></td>
    <td align="center"><a href="docs/screenshots/settings.webp"><img src="docs/screenshots/settings.webp" alt="设置中的缓存与维护工具" width="266" /></a></td>
  </tr>
  <tr>
    <td align="center"><sub>灯箱预览与信息面板</sub></td>
    <td align="center"><sub>正方形网格视图</sub></td>
    <td align="center"><sub>设置 · 缩略图缓存与维护工具</sub></td>
  </tr>
</table>

<p align="center"><sub>截图取自实际运行的 Imagin 桌面端。演示图库使用公共领域与 CC0 图片，来源见 <a href="docs/screenshots/SOURCES.md">docs/screenshots/SOURCES.md</a>。</sub></p>

## 目录

- [亮点](#亮点)
- [下载与安装](#下载与安装)
- [快速上手](#快速上手)
  - [常用快捷键](#常用快捷键)
- [功能概览](#功能概览)
  - [文件夹与图库管理](#文件夹与图库管理)
  - [图片文字搜索](#图片文字搜索)
  - [AI 语义搜图](#ai-语义搜图)
  - [浏览与灯箱](#浏览与灯箱)
  - [收藏与标签](#收藏与标签)
  - [缩略图缓存与索引](#缩略图缓存与索引)
  - [外观、设置与托盘](#外观设置与托盘)
- [数据与缓存](#数据与缓存)
- [开发](#开发)
- [平台支持与已知限制](#平台支持与已知限制)
- [贡献与反馈](#贡献与反馈)
- [License](#license)

## 亮点

- **为浏览而生**：瀑布流 / 正方形网格双视图、滚动优先加载、灯箱缩放平移与相邻图片预载
- **本地优先**：原始图片只读不改，索引和 WebP 缩略图缓存在各文件夹的 `.imagin_cache/` 中。可选的 OCR 模型按需联网下载，识别与搜索均在本机完成
- **整理不求人**：跨文件夹通配符搜索，按文件夹独立管理收藏与标签
- **按你的习惯来**：简体中文 / English 界面（默认跟随系统）、主题与强调色、灯箱滚轮行为、快捷键、自绘 / 原生标题栏均可配置
- **托盘常驻**：关闭主窗口时可选择最小化到系统托盘，在后台继续运行

## 下载与安装

前往 [Releases](https://github.com/BUGJI/Imagin/releases) 下载对应平台的安装包：

- Windows：`.exe`（NSIS）或 `.msi`
- Linux：`.deb`、`.rpm` 或 `.AppImage`
- macOS：`.dmg`（Apple Silicon 与 Intel 分别下载）

> 当前为未签名构建，首次打开时系统可能提示需要手动允许。

也可以从源码构建运行。先从[开发环境要求](#环境要求)安装 Node.js 与 Rust，然后：

```bash
git clone https://github.com/BUGJI/Imagin.git
cd Imagin
npm install

# 直接启动开发窗口
npm run tauri dev

# 或构建并打包桌面安装包（输出到 src-tauri/target/release/bundle/）
npm run tauri build
```

## 快速上手

1. **添加文件夹**：点击工具栏的文件夹标题或侧栏的「添加文件夹」按钮，选择一个本地文件夹；也可以直接把文件夹拖进窗口。首次添加后会自动开始扫描并生成缩略图。
2. **开始浏览**：等待任务进度完成即可。顶部可切换瀑布流 / 网格视图，并拖动滑杆缩放卡片；点击侧栏目录树可按子文件夹筛选，点击卡片或按 `Enter` / `Space` 打开灯箱。
3. **更新内容**：应用不会实时监听磁盘。往文件夹里新增或修改图片后，在侧栏文件夹的「更多操作」/ 右键菜单中点击「更新索引」（或到 设置 → 缓存 → 维护工具）执行增量扫描；原图变化后也要先更新索引，界面才会请求新内容。

启动时拖入的文件夹会在初始列表加载完成后依次导入。连续拖入多个文件夹时，其中一个无法添加也会继续处理后面的文件夹。

移除文件夹不会删除原图。可以选择一并删除该文件夹下的 `.imagin_cache/`。如果路径已失效或链接改指了其他目录，Imagin 只移除登记并提示未清理缓存。

### 常用快捷键

| 场景 | 快捷键 | 作用 |
| --- | --- | --- |
| 图库 | 方向键 / `Home` / `End` / `PageUp` / `PageDown` | 移动卡片焦点、跳到首末张、翻页 |
| 图库 | `Enter` / `Space` | 打开当前卡片 |
| 图库 | `Ctrl+F` | 聚焦搜索框 |
| 图库 | `S` | 收藏 / 取消收藏（启用收藏且卡片显示收藏按钮时可用） |
| 搜索框 | `Enter` / `Esc` | 执行搜索 / 清空搜索 |
| 图库 / 灯箱 | `Ctrl+C` | 复制：卡片始终复制原文件；灯箱按设置复制原文件或位图 |
| 图库 / 灯箱 | `Ctrl+Shift+C` | 复制完整路径 |
| 灯箱 | `←` / `→` | 切换上一张 / 下一张（自动跳过无法解码的项目） |
| 灯箱 | `Esc` | 关闭灯箱 |
| 灯箱 | `+` / `-` | 放大 / 缩小 |
| 灯箱 | `0` 或双击 | 重置缩放（适配窗口） |
| 灯箱 | `I` | 显示 / 隐藏图片信息 |
| 灯箱 | `S` | 收藏 / 取消收藏 |

完整快捷键见应用内 **设置 → 快捷键**，灯箱 `Ctrl+C` 复制原文件还是位图也可在那里切换。macOS 上 `Ctrl` 对应 `Cmd`。

## 功能概览

### 文件夹与图库管理

- 通过系统选择框或直接拖入窗口添加本地文件夹，文件夹列表持久化保存
- 可在应用内重命名显示名（不改磁盘目录名）、置顶、拖拽调整顺序，或按名称 / 添加时间 / 图片数量 / 最近访问排序
- 递归扫描子目录，支持 18 个图片扩展名：
  `png · jpg · jpeg · gif · bmp · tif · tiff · ico · tga · pnm · pbm · pgm · ppm · pam · qoi · hdr · dds · webp`
- 自动跳过 `.imagin_cache`、`$RECYCLE.BIN`、`System Volume Information`。默认排除以 `.` 开头或带隐藏属性的文件夹（根目录本身不受影响），可在设置「图库管理 → 文件夹与侧栏」中关闭
- 移除文件夹不会删除原图，可选择一并删除 `.imagin_cache`；路径不可用时给出标记并支持重新检测
- 跨所有已添加文件夹按文件名搜索：`Enter` 触发，支持 `*` / `?` 通配符，按完全匹配 > 前缀 > 子串排序，清空搜索框退出
- 侧栏目录树展示当前文件夹及所有子目录与递归图片数量，支持输入过滤并防抖，按文件夹记忆展开状态；侧栏可折叠，通知中心记录最近操作与任务结果

### 图片文字搜索

1. 打开「设置 → 图库管理 → OCR 文字搜索」，开启「搜索图片中的文字」（默认关闭）。
2. 点击「下载模型」，从 Hugging Face 下载 PP-OCRv5 轻量模型（约 20.5 MiB）。选择已完成索引的图片文件夹，点击「识别待处理图片」。
3. 在图库按 `Ctrl+F`，输入图片中的文字并按 `Enter`。例如，图片里有「订单编号 20261228」，搜「订单」或「1228」都能找到。文字命中优先，同一图片只显示一次。带 `*` 或 `?` 的查询只搜文件名。
4. 打开图片后按 `I`，可在信息面板中查看和复制文字。

可选「更新索引后自动识别」补齐新增、变化或识别参数已更新的图片。任务取消后可以继续处理剩余图片。同一参数下识别失败的图片不会反复重试，可用「重新识别全部」重试。

**隐私提示**　识别文字以明文保存在各文件夹的 `.imagin_cache/cache.db` 中，可能随文件夹共享或同步。关闭搜索或卸载模型都会保留文字，重新开启搜索后无需模型也能检索。要移除某个文件夹的文字，请使用「清除文字缓存」，原图与缩略图不受影响。

### AI 语义搜图

提供两种运行方式（不内置推理服务，也不需要安装 Ollama 等外部程序）：

- **远端模板 API**：选择内置远端预设或新建自定义嵌入配置（URL、请求头、请求体模板与响应向量路径）。模板只做占位符替换，不执行脚本。
- **本地 ONNX 模型包**：在设置页下载并校验内置模型包（应用内按文件大小与 SHA-256 校验，暂存后原子发布），推理全程在进程内完成。内置的 Chinese-CLIP ViT-B/16 ONNX 为候选配置（界面显示「未验证」，需真实模型验收后标记已验证）。

1. 打开「设置 → 图库管理 → AI 语义搜图」，选择远端预设或新建自定义配置，或下载并「使用此模型」创建本地配置。
2. 远端配置需填写并保存 API Key（保存在系统钥匙串；钥匙串不可用时仅保存在本次会话内存，不会写入数据库）；本地配置无需 URL 或 Key。
3. 远端配置需在「隐私确认与授权」中分别确认是否允许发送查询文本、是否允许向某个图库发送图片建立向量，以及是否允许更新索引后自动补图（仅按增量清单发送）。授权按用途和图库独立生效；修改模板或服务地址会递增配置版本并撤销旧授权。本地配置不发起远端请求，无需授权。
4. 选择图库后点击「开始建立」，可随时取消；中断后可继续，失败项可只重试。清理向量空间或旧空间不会删除原图与缩略图。
5. 在顶部搜索框切换到「按画面搜」，输入自然语言描述并按 `Enter`。结果按相似度排序，卡片显示两位小数分数（仅表示相对排序，不是百分比）；顶部显示覆盖张数以及继续建立/重试入口。
6. 可选精排：在设置页配置精排预设/自定义模板并保存 API Key，选择关闭、手动或自动模式，并按图库确认单次最多发送的候选张数。手动模式在结果头部点击「精排当前结果」；自动模式每次主动查询最多发送一次。精排失败或候选被替换时保留未精排结果与召回顺序。

**隐私与费用提示**　远端模式会在获得授权后上传去除 EXIF 元数据并缩放重编码后的图片或查询文本，可能产生服务费用并受频率限制；启用远端精排时查询文本与候选图片也会发送到精排服务，即使向量全部在本地生成，界面会显示「实际链路与发送范围」。本地模式除主动下载模型外不联网。向量保存在各图库的 `.imagin_cache/cache.db` 中，会随文件夹同步或共享，可按向量空间清除。设计详见 [docs/embedding-design.md](docs/embedding-design.md)，实现细节见 [docs/architecture.md](docs/architecture.md)。

### 浏览与灯箱

- **瀑布流 / 正方形网格**双视图，仅渲染可视区域卡片；缩放从 0.5× 起，默认 1.5×，上限默认 2×、可在设置中调至 8×
- 一次加载当前视图全部图片并计算完整布局，滚动位置稳定；**滚动优先加载**：滚动中只加载严格位于视口内的卡片，停止滚动 180ms 后再加载缓冲区图片
- 卡片支持骨架屏懒加载与淡入、悬停显示文件名、`Tab` 聚焦、`Enter` / `Space` 打开；文件名与格式角标可分别设为隐藏 / 悬停显示 / 常显
- 缩略图缺失时自动降级显示原图并标记「原图」；原图也无法解码时显示占位
- 用 `Tab` 进入图库时，焦点落在可见卡片上。用 `PageUp` / `PageDown` 可跨过超高卡片，最后一行未排满时也能向下翻到末行。
- **灯箱预览**：查看原图，`Esc` 或点击空白关闭，`←` / `→` 切换并自动跳过无法解码的项目
- 原图加载期间使用模糊缩略图占位，加载提示延迟出现在左上角。默认立即预载前后各 2 张原图，并保留附近的在途请求
- 滚轮可配置为缩放（默认 50%–800%，以中心为锚点）或切换图片（按滚动量累积，支持一次滚动切换多张）；放大后拖动平移并限制在可视范围内，双击复位，`0` 重置缩放，`+` / `-` 缩放
- `I` 显示 / 隐藏信息面板：文件名、相对路径、尺寸、格式、大小、修改时间与缩略图状态
- 支持复制原文件或图片内容（位图）（`Ctrl+C`，可在 设置 → 快捷键 切换）、复制完整路径（`Ctrl+Shift+C`）及在系统文件管理器中显示（Windows 资源管理器 / macOS Finder）
- WebView 无法解码的原图格式（如 TIFF / TGA / QOI / PNM）自动降级显示缓存缩略图；管理键盘焦点，关闭灯箱后焦点归还并自动滚动到当前图片

### 收藏与标签

- 收藏与标签按文件夹独立管理，保存在应用级 SQLite 数据库中，可在设置中启用或停用
- 跨图库搜索先显示图片，再加载命中文件夹的星标。加载期间点击空星会保留已有收藏，点亮后再次点击才会取消。
- 灯箱星标按钮或 `S` 切换收藏，卡片左上角也可直接点亮星标；侧栏「我的收藏」集中浏览，收藏页支持清空当前文件夹收藏
- 灯箱内可选择已有标签或输入新名称创建。读取原有标签时暂时禁用编辑，读取失败可点击「重试」。侧栏标签列表含图片数量，点击即可筛选浏览
- 标签页支持新建、重命名、删除标签与跳转查看；可多选标签合并（合并到已有标签或新建目标标签），重命名为同名标签时也可直接选择合并
- 移除文件夹时自动清理对应收藏与标签。移除文件夹或删除标签时，如果数据库写入失败，原有收藏、标签和图片关联会保留

### 缩略图缓存与索引

- **增量更新**：只处理新增、尺寸或 mtime 变化、缩略图缺失的图片，并清理已不存在图片的记录与缩略图
- **重建缓存**：按当前设置重新生成并覆盖全部缩略图
- **维护工具**：支持对任意文件夹执行 更新索引 / 重建缓存 / 扫描缓存 / 清理缓存（含孤儿缩略图）
- 扫描或清理缓存时，索引写入成功后才删除孤儿缩略图。无法确认已索引原图状态时，会保留对应缩略图并报告异常
- 遇到无法用 UTF-8 表示的图片路径时，跳过这些图片并提示扫描不完整。若所选文件夹的实际路径无法表示，添加会失败，可重命名后重试
- 可配置缩略图最大宽度（64–4096，默认 512）、WebP 质量（1–100，默认 80）、解码内存预算（64–16384 MB，默认 1024 MB）；单张解码还受尺寸 / 像素上限保护
- 仅当原图宽度超过阈值时等比缩小，否则按原尺寸转码为有损 WebP；解码前自动按 EXIF 校正方向；GIF 缩略图取首帧（灯箱原图保留完整动画）；ICO 选择面积最大的条目解码
- 扩展名与内容不符时按文件签名回退识别；解码失败或损坏文件标记为 `failed` 且不中断任务，增量更新不重试，重建缓存时重试
- 并行解析图片尺寸供瀑布流排版。更新索引或重建缓存时，在索引提交前检测到取消会保留原索引和旧缩略图。生成缩略图期间取消则保留已完成结果。任务期间显示实时进度并暂停预览，完成后自动刷新
- 索引、协议、缓存头与内存 / 异常策略等内部细节见 [docs/architecture.md](docs/architecture.md)

### 外观、设置与托盘

- 主题：亮色 / 暗色（可开启“暗色默认使用纯黑”切换到 AMOLED 纯黑），可自定义界面强调色；可关闭界面动画与模糊效果
- 灯箱滚轮行为、缩放上下限与每档倍率可调
- 默认使用自绘标题栏（拖动、双击最大化 / 还原、最小化 / 最大化 / 关闭），可切换为原生标题栏
- **系统托盘**：左键点击托盘图标显示主窗口，右键菜单可显示主窗口或退出；关闭主窗口时的行为可选 询问 / 直接关闭 / 最小化到托盘，询问框可勾选“记住我的选择”
- **窗口状态记忆**：默认在退出时保存主窗口大小、位置与最大化状态，下次启动时恢复；显示器布局变化导致窗口完全不可见时回退到默认居中窗口，可在 设置 → 界面 关闭
- 设置按外观（主题 / 界面）、图片浏览（网格 / 卡片 / 灯箱 / 快捷键）、图库管理（文件夹与侧栏 / 收藏 / 标签 / 缓存 / OCR 文字搜索 / AI 语义搜图）分组，开发者选项与关于有独立入口
- 左侧搜索框支持按名称、描述或别名（如「深色」「缩略图质量」「后缀」）查找设置。点击结果，或用 ↑ / ↓ 选择后按 Enter，直接跳转并高亮对应选项。按 Esc 清空搜索
- 快捷键页集中展示灯箱与图库快捷键，并可设置灯箱 `Ctrl+C` 复制原文件还是图片内容（位图）
- 在「开发者选项 → 灯箱」可将预载调为前后各 1 张、前后各 2 张或关闭。开启「延后预载」后，停止翻页 150 毫秒才开始预载相邻原图，当前图片仍会立即加载
- 开发者选项还可调缓冲区懒加载与预加载距离、卡片比例限制、缩放算法与小图跳过上限。关闭开发者选项会恢复该页默认值
- **更新检测与安装**：自动检查可关闭；检测时机可选 仅启动时 / 每小时 / 每 3、6、12 小时 / 每天（默认）/ 每周 / 每月。发现新版本后可按「更新方式」二选一：跳转 GitHub Release 发布页（默认），或在应用内下载并安装签名更新包；应用内更新不可用或安装失败时可回退到发布页。也支持随时手动检查

## 数据与缓存

缓存写在每个已添加文件夹下的 `.imagin_cache/` 中，原始图片只读不改：

```text
<folder>/
├── .imagin_cache/
│   ├── cache.db                 # SQLite (WAL)：索引、缩略图状态、可选 OCR 文字与索引、可选图片向量
│   └── thumbs/
│       └── 风景/山脉.jpg.webp    # 保留相对路径与原文件名，追加 .webp
└── 风景/山脉.jpg
```

- 缩略图与原图通过自定义 `imagin` 协议提供，不经过 IPC 传字节，响应带 MIME、`ETag` 与 `304`；两者均使用长期 `immutable` 缓存，URL 携带索引版本，源文件变化需执行「更新索引」扫描后才会切换
- 应用级数据库保存文件夹列表、设置、收藏与标签，路径为：
  - Windows：`%APPDATA%\com.bugji.imagin\imagin.db`
  - macOS：`~/Library/Application Support/com.bugji.imagin/imagin.db`
  - Linux：`~/.local/share/com.bugji.imagin/imagin.db`
- `files` 表字段、缓存失效规则、解码内存预算与异常处理见 [docs/architecture.md](docs/architecture.md)

## 开发

### 环境要求

- **Node.js ≥ 22.18**：`npm run test:ui` 直接运行 TypeScript 源码，依赖 Node 默认开启的类型擦除（22.6–22.17 需加 `--experimental-strip-types`，Node 20 不支持）；仓库 `.nvmrc` 与 CI 固定使用 22.18.0
- **Rust ≥ 1.94**（MSVC 工具链）；仓库 `rust-toolchain.toml` 与 CI 固定使用 1.94.0；Windows 需 WebView2 Runtime（Win11 已内置）
- 各平台 Tauri 2 系统依赖见 [Tauri 文档](https://v2.tauri.app/start/prerequisites/)

### 常用命令

| 命令 | 作用 |
| --- | --- |
| `npm install` | 安装前端依赖 |
| `npm run tauri dev` | 启动 Vite 开发服务器 + Tauri 窗口 |
| `npm run build` | 类型检查并构建前端 |
| `npm run tauri build` | 构建并打包桌面安装包 |
| `npx tauri build --debug --no-bundle` | 仅构建 Rust 侧调试可执行文件 |
| `npm test` | 运行 Rust 单元测试（`cargo test`） |
| `npm run test:ui` | 运行前端脚本测试（`node --test scripts/*.test.mjs`） |
| `npm run check` | 质量门：typecheck + lint（ESLint + Clippy）+ fmt:check + test:ui |
| `npm run lint` / `npm run fmt` | 代码检查（ESLint + Clippy）/ Rust 代码格式化 |

CI 使用 `npm ci` 与 `--locked` 运行检查与测试，以保证依赖版本可复现。提交前建议同时跑通 `npm run check` 与 `npm test`。

CI 在 `main` push、PR 与手动触发时运行前端检查、Rust 格式 / Clippy / 单元测试（Ubuntu、Windows、macOS）。PR 默认只做 Linux 单平台安装包冒烟构建（`src-tauri/tauri.ci.conf.json` 会关闭更新包签名，fork PR 无需 Secrets）；`main` push、手动触发或带 `ci:full-package` 标签的 PR 会构建 Windows / Linux / macOS 三平台安装包并上传 Artifact。

发布由推送 `vX.Y.Z` 标签触发。Release workflow 先执行预检（校验标签与 `package.json`、`package-lock.json`、`tauri.conf.json`、`Cargo.toml`、`Cargo.lock` 的版本一致，检查签名密钥，并复用 CI 完成全部检查），再由单个任务创建草稿 Release、四个平台矩阵任务上传安装包与更新包签名，最后统一生成并上传 `latest.json` 与 `SHA256SUMS`，避免并行任务互相覆盖更新清单。应用内更新依赖签名更新包与 `latest.json`：仓库 Secrets 需配置 `TAURI_SIGNING_PRIVATE_KEY`（对应公钥已写入 `src-tauri/tauri.conf.json`；如私钥设置了密码，再配置 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`），发布草稿 Release 后客户端才能检测到应用内更新。可在仓库设置中为 `release` Environment 配置 Required reviewers、为 `v*` 标签配置 Tag protection rules 以保护发布流程。本地执行 `npm run tauri build` 生成更新包时也需设置同名环境变量。此处的“签名”是 Tauri Updater 的更新包校验，不等同于 macOS / Windows 的系统级代码签名；应用内更新不可用或安装失败时仍可回退到发布页手动下载。

生成测试图片（各种尺寸 / 格式、损坏文件、错扩展名、GIF 动图、中文及特殊字符路径）：

```bash
cargo run --manifest-path src-tauri/Cargo.toml --example gen_samples -- ./samples
```

### 项目结构

```text
src/          Vue 3 前端（components、stores、composables、api、utils）
src-tauri/    Rust 后端（缓存与索引、imagin 协议、托盘、命令）
scripts/      前端单元测试（node --test）
docs/         实现细节、状态归属与性能基准文档
```

### 技术栈

- **桌面框架**：Tauri 2（Rust 后端 + WebView2 / WKWebView / WebKitGTK）
- **前端**：Vue 3 + TypeScript + Vite + Element Plus，图标使用 [lucide-vue-next](https://lucide.dev/)
- **Rust**：`rusqlite`（bundled SQLite, WAL）、`image`、`webp`、`ico`、`kamadak-exif`、`rayon`、`walkdir`、`tauri-plugin-dialog`、`arboard`
- 具体依赖版本以 `package.json` 与 `src-tauri/Cargo.lock` 为准

### 相关文档

- [实现细节与运行时约束](docs/architecture.md)
- [前端 Store 状态归属与跨 Store 协调](docs/state-ownership.md)
- [缓存 SQLite 查询基线](docs/cache-query-baseline.md)

## 平台支持与已知限制

| 平台 | 状态 |
| --- | --- |
| Windows（WebView2） | 主要开发与验证平台 |
| macOS（WKWebView） | 未实测 |
| Linux（WebKitGTK） | 虚拟滚动与解码性能未实测；不支持复制原文件到剪贴板，复制位图依赖桌面剪贴板管理器 |

- 内置远端嵌入/精排预设与本地模型包均标记「未验证」，需真实服务/模型验收后填写 `verifiedAt`；模板导入导出、WebDAV 同步或远程根尚未提供
- 界面文案仅简体中文
- 收藏与标签按文件夹保存，暂不支持跨文件夹聚合；标签合并仅在同一文件夹内进行
- 不实时监听文件系统变更，需手动执行「更新索引」；缓存失效规则见[数据与缓存](#数据与缓存)
- 全局同一时间只运行一个缓存任务（前端本地排队）
- 复制图片内容（位图）受源文件大小（≤ 256 MB）、图片解码尺寸 / 像素上限与解码内存预算保护，同一时间只允许一个复制任务；Linux X11 下需由桌面剪贴板管理器接管数据，否则应用释放剪贴板实例后内容可能无法粘贴
- 异常尺寸图片（单边超过 65535px 或总像素超过 2 亿）会被拒绝并标记失败；其余内存预算与平台细节见 [实现细节与运行时约束](docs/architecture.md)

## 贡献与反馈

- 遇到问题或有功能建议：欢迎在 [Issues](https://github.com/BUGJI/Imagin/issues) 反馈，尽量附上系统版本、操作步骤与复现样本（注意脱敏）。
- 欢迎提交 Pull Request；涉及较大改动时建议先在 Issue 中说明。提交前请确保 `npm run check` 与 `npm test` 通过；功能或交互变更请同步更新本 README 与 [docs/](docs/) 中的相关文档。

## License

[MIT](LICENSE) © 2026 BUGJI
