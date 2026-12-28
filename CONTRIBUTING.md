# 贡献指南

感谢你愿意为 Imagin 做出贡献！无论是报告问题、提出建议、改进文档还是提交代码，都很有帮助。

## 报告问题与提出建议

- 提交前先搜索 [Issues](https://github.com/BUGJI/Imagin/issues)，避免重复。
- 报告 Bug 时请尽量包含：Imagin 版本、操作系统、复现步骤、期望结果、实际结果，以及相关截图或日志。涉及特定图片时请附上可复现的脱敏样本。
- 提出功能建议时，请说明使用场景和希望解决的问题；涉及较大改动时建议先开 Issue 讨论方案，再开始实现。

## 开发环境

| 依赖 | 版本要求 | 说明 |
| --- | --- | --- |
| Node.js | ≥ 22.18 | 仓库 `.nvmrc` 与 CI 固定为 22.18.0；前端脚本测试依赖 Node 的类型擦除能力 |
| Rust | ≥ 1.94 | 仓库 `rust-toolchain.toml` 与 CI 固定为 1.94.0，需要 `rustfmt` 与 `clippy` |
| Tauri 2 系统依赖 | 见 [Tauri Prerequisites](https://v2.tauri.app/start/prerequisites/) | Windows 需要 WebView2 Runtime（Windows 11 已内置） |

克隆仓库并安装依赖：

```bash
git clone https://github.com/BUGJI/Imagin.git
cd Imagin
npm ci
```

开发时使用 `npm run tauri dev` 启动 Vite 开发服务器与 Tauri 窗口。

## 常用命令

| 命令 | 作用 |
| --- | --- |
| `npm run tauri dev` | 启动开发窗口 |
| `npm run build` | 类型检查并构建前端 |
| `npm run tauri build` | 构建并打包桌面安装包 |
| `npm test` | 运行 Rust 单元测试 |
| `npm run test:ui` | 运行前端脚本测试（`node --test scripts/*.test.mjs`） |
| `npm run typecheck` | Vue / TypeScript 类型检查 |
| `npm run lint` | 运行 ESLint 与 Clippy |
| `npm run fmt` / `npm run fmt:check` | 格式化 / 检查 Rust 代码格式 |
| `npm run check` | 质量门：typecheck + ESLint + Clippy + fmt:check + 前端脚本测试 |

提交 Pull Request 前，请至少确保以下命令通过：

```bash
npm run check
npm test
npm run build
```

CI 使用 `npm ci` 与 `--locked` 运行检查与测试。如果修改了 `package.json` 或 `src-tauri/Cargo.toml`，请同步提交更新后的 `package-lock.json` / `Cargo.lock`，否则 CI 可能失败。

需要测试图片时，可以生成各种尺寸、格式、损坏文件、错扩展名、GIF 动图及中文路径样本：

```bash
cargo run --manifest-path src-tauri/Cargo.toml --example gen_samples -- ./samples
```

## 代码约定

### 通用

- 保持改动聚焦，避免在同一提交中混入无关重构或格式化。
- 原始图片始终只读，缓存与索引只能写入各文件夹下的 `.imagin_cache/`，应用级数据保存在 `imagin.db`。
- 用户可见的行为变化需要同步更新 [README.md](README.md)；内部实现或约束变化需要更新 [docs/architecture.md](docs/architecture.md) 等相关文档。
- 建议使用 Conventional Commits 风格的提交信息，例如 `feat: ...`、`fix: ...`、`perf: ...`、`docs: ...`、`chore: ...`。

### 前端（Vue 3 + TypeScript）

- 使用 `<script setup lang="ts">`，遵循现有目录划分：`components/`、`stores/`、`composables/`、`api/`、`utils/`。
- 界面文案使用 `src/i18n` 的 `t` / `tp` / `tList`，不要硬编码可见字符串；新增文案必须同时更新 `src/i18n/locales/zh-CN.ts` 与 `en-US.ts`，并保持键结构一致。
- Store 只直接修改自己拥有的状态，跨 Store 协作统一通过 `stores/coordinator.ts`、`actions.ts`、`rootActions.ts` 中的公开 action 完成。新增或调整状态归属前请阅读 [docs/state-ownership.md](docs/state-ownership.md)。
- Element Plus 组件按需注册在 `src/elementPlus.ts`，模板新增 `<el-*>` 组件时需同步注册（`scripts/elementPlus.test.mjs` 会检查模板覆盖）。
- 图标使用 `lucide-vue-next`。适合抽离的纯逻辑（搜索排序、滚轮导航、更新策略等）放到 `utils/` 或 composable，并在 `scripts/*.test.mjs` 中补充 `node --test` 测试。
- 新增设置项通常需要同步 `src/types/settings.ts`、`src/stores/preferences.ts`、`src/components/settings/catalog.ts`、对应设置页以及中英文语言包，并补充或调整设置搜索测试。
- 后端返回的 `AppError` 通过 `code` 映射到 `errors.*` 文案；新增错误码时请同步两种语言包。

### 后端（Rust / Tauri）

- 提交前运行 `npm run fmt`，并确保 `clippy --all-targets -- -D warnings` 通过。
- 缓存任务统一由全局 `JobManager` 调度，同一时间只运行一个任务；新增任务类型需正确处理进度上报、取消、错误隔离与完成后的前端刷新事件。
- 修改 `cache.db` 表结构或查询时，注意迁移兼容、失效规则与大数据量下的性能，并补充单元测试；涉及查询性能的变化可参考 [docs/cache-query-baseline.md](docs/cache-query-baseline.md) 更新基准。
- 命令错误使用 `AppError` 返回可本地化的错误码，避免把底层错误直接暴露给界面；后台线程 panic 由统一的 unwind 策略收敛为失败结果。
- 跨平台改动需考虑 Windows、macOS 与 Linux 的路径和系统能力差异（例如剪贴板与文件管理器集成）。

## 提交 Pull Request

1. 从 `main` 创建分支，完成改动并保持提交历史清晰。
2. 补齐或更新相关测试；界面改动请附上改动前后的截图或简短录屏。
3. 在 [CHANGELOG.md](CHANGELOG.md) 的 `未发布` 小节下按 `Added` / `Changed` / `Fixed` / `Removed` 记录用户可见的变化。
4. 确认 `npm run check`、`npm test` 与 `npm run build` 通过。
5. 创建 Pull Request，说明改动内容、关联 Issue 以及验证方式。

CI 会在 PR 上运行前端检查与构建、三平台 Rust 格式 / Clippy / 单元测试，并默认只做 Linux 单平台安装包冒烟构建（`src-tauri/tauri.ci.conf.json` 关闭更新包签名，fork PR 无需 Secrets）。推送到 `main` 时构建 Windows / Linux 安装包；macOS 安装包通过 `workflow_dispatch` 或为 PR 添加 `ci:full-package` 标签触发完整矩阵构建。

> GitHub 托管 macOS runner 在高峰期可能出现容量不足：任务约 15 分钟未分配到机器就会被取消（日志提示 `The job was not acquired by Runner of type hosted`），这与 `timeout-minutes` 无关。如遇此情况，可只重跑失败的任务：`gh run rerun <run-id> --job <job-id>`。

## 发布流程（维护者）

1. 更新版本号，确保以下文件中的版本一致：`package.json`、`package-lock.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`。可运行 `node scripts/check-release-version.mjs vX.Y.Z` 校验。
2. 将 [CHANGELOG.md](CHANGELOG.md) 的 `未发布` 内容整理为新的版本小节并标注日期。
3. 推送 `vX.Y.Z` 标签触发 Release workflow。流程会校验版本与签名密钥、复用 CI 检查、创建草稿 Release，并构建上传各平台安装包、更新包与 `latest.json`。
4. 仓库 Secrets 需配置 `TAURI_SIGNING_PRIVATE_KEY`；如私钥设置了密码，再配置 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。草稿 Release 发布后，客户端才能检测到应用内更新。

## 许可

本项目采用 [MIT License](LICENSE)。提交贡献即表示你同意以相同的许可发布你的贡献。
