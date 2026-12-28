# 实现细节与运行时约束

本文记录从 [README](../README.md) 拆出的内部实现说明，面向二次开发与问题排查；用户向的功能介绍见 README。

## 缓存目录与数据库

- 缓存写在每个根目录（已添加文件夹）下的 `.imagin_cache/`，原始图片只读不改：

```text
<folder>/
├── .imagin_cache/
│   ├── cache.db                 # SQLite (WAL)：索引 + 缩略图状态
│   └── thumbs/
│       └── 风景/山脉.jpg.webp    # 保留相对路径与原文件名，追加 .webp
└── 风景/山脉.jpg
```

- `files` 表记录相对路径、大小、mtime、原始尺寸、`thumb_state`（`pending` / `ok` / `failed`）、缩略图尺寸与体积、错误信息、`updated_at`
- 应用级数据库保存根目录列表、设置、收藏与标签；Windows 路径为 `%APPDATA%\com.bugji.imagin\imagin.db`
- 前端 Store 状态归属与跨 Store 协调规则见 [state-ownership.md](state-ownership.md)

## 索引与缩略图任务

- **增量更新**：只处理新增、尺寸或 mtime 变化、缩略图缺失的图片，并清理已不存在图片的记录与缩略图
- **重建缓存**：按当前设置重新生成并覆盖全部缩略图
- **维护工具**：支持对任意文件夹执行 更新索引 / 重建缓存 / 扫描缓存 / 清理缓存（含孤儿缩略图）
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
