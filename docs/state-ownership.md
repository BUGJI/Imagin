# 前端 Store 状态归属与跨 Store 协调（Issue #18）

保留现有 Vue reactive store 结构，不引入完整状态机或重写。跨 store 的修改统一通过
公开 action 或 `stores/coordinator.ts` 显式编排；不新增隐式订阅链。

## 状态归属

| Store | 拥有的状态 | 更新职责 |
| --- | --- | --- |
| `stores/library.ts` | `library`（根目录列表、当前根/视图/文件夹/查询、标签视图标题、加载状态、语义结果与精排状态）、`imageItems`、`searchText` | 根目录与当前视图切换、图片列表加载、文件夹/标签/收藏视图状态；提供 `reloadCurrentView`、`rerankCurrent`、`syncFavoritesItems`、`syncActiveTagName` 等公开 action；新查询递增代际并丢弃迟到的召回/精排响应，失败保留召回顺序 |
| `stores/favorites.ts` | `favorites`（各根收藏关系、收藏列表/加载状态） | 收藏关系读取/切换/清空；只处理收藏域，不感知当前视图 |
| `stores/tags.ts` | `tagState`（当前根标签列表） | 标签列表加载、创建/重命名/合并/删除、图片标签读取/保存；只处理标签域 |
| `stores/job.ts` | `job`（当前任务、进度、本地队列、取消状态） | 任务入队/取消/进度事件处理；通过 `library` 的公开刷新 action 在任务完成后刷新图库；提供任务完成监听供协调自动补图，入队保留不可变目标（含 `trigger` 与 `updateId`） |
| `stores/ocr.ts` | OCR 设置、模型状态、下载进度 | 管理模型安装和卸载，关闭设置页仍可跟踪下载。通过 `library` 的公开 action 刷新已有搜索，识别与清除任务交给 `job` |
| `stores/embedding.ts` | 嵌入/精排预设与配置档目录、本地模型包状态与下载进度、授权（含精排单次上限）、覆盖率统计、活动配置、API Key 是否已设置、加载状态 | 读取/保存/删除嵌入与精排配置档、写入或清除钥匙串密钥、确认/撤销用途授权、刷新覆盖率；下载/取消/卸载本地 ONNX 模型包并通过 `embedding-model-progress` / `embedding-models-changed` 更新状态，本地模型就绪后创建本地配置档；通过 `job` 的任务完成监听在更新索引后按增量清单与授权入队自动补图；通过 `library` 的公开 action 同步语义搜索与禁用状态，嵌入/清理任务通过 `job` 的 `enqueueEmbed` 携带不可变目标入队；监听 `embedding-index-changed` 只刷新本地统计，不自动重发远端查询 |
| `stores/settings.ts` / `stores/preferences.ts` | 用户设置与派生偏好 | 设置持久化与读取；组件消费，不直接修改其他业务 store |
| `stores/rootPrefs.ts` | 根目录别名/置顶/排序/最近访问等偏好 | 计算派生根目录展示数据；可只读引用 `library`/`job`，不写入它们 |
| `stores/rootActions.ts` / `stores/actions.ts` | 无独立业务状态（仅 UI 过渡状态如 `addingFolder`） | 根目录与文件夹添加的显式流程编排 |
| `stores/coordinator.ts` | 无状态 | 跨 store 流程协调层：收藏/标签/移除根目录后的联动刷新 |
| `stores/updater.ts` | `updateState`（更新检查 / 下载安装状态、进度与远端 Release 信息） | 按 `autoCheckUpdates`、`updateCheckInterval` 与 `updateMode` 安排自动检查、应用内下载安装与重启、回退发布页、手动检查；只读偏好设置，不写入其他业务 store |

## 跨 Store 协调规则

1. 一个 store 只直接修改自己拥有的状态；读取其他 store 的公开状态用于派生计算是允许的。
2. 跨 store 副作用必须通过其他 store 的公开 action 或 `coordinator.ts`，不得直接改字段
   （例如组件不得写 `library.activeTagName`，改用 `syncActiveTagName`）。
3. 组件不再重复刷新判断逻辑，直接调用协调 action：
   - `toggleFavoriteAndSync`：切换收藏并在收藏视图同步列表（`ImageCard` / `ImageContextMenu` / `Lightbox`）
   - `saveImageTagsAndSync`：保存图片标签并在标签视图刷新当前列表（`Lightbox`）
   - `renameTagAndSync`：重命名标签并同步当前标签视图标题（`TagsPage`）
   - `mergeTagsAndSync`：合并标签；当前查看源标签时切换到目标标签视图，查看目标标签时刷新图片列表（`TagsPage`）
   - `deleteTagAndSync`：删除标签并退出/刷新受影响的标签视图（`TagsPage`）
   - `clearFavoritesAndSync`：清空收藏并同步收藏视图（`FavoritesPage`）
   - `removeRootAndCleanup`：移除根目录后按最新根目录列表清理 `job` 队列（`App.vue`）
   - `addFolderFlow`（`actions.ts`）：选择/添加文件夹并入队更新任务
   - 语义搜图：`library` 持有 `searchMode`、查询、结果、分数、覆盖状态与精排状态；`embedding.ts` 在启用状态/活动配置变化后调用 `library` 的公开 action（`disableSemanticSearch` / `refreshSemanticSearch`）协调模式与搜索刷新；`library.updateSemanticCoverage` 仅由本地索引事件更新覆盖，不触发新的远端查询；`library.rerankCurrent` 使用后端签发的 `searchId` 并在新查询后代际保护丢弃迟到结果；`App.vue` 在 `rerankMode = auto` 时仅对新的成功语义结果触发一次精排；新建/重试/重建/清理向量任务通过 `job.enqueue` 传入 `EmbeddingJobTarget` 并在队列中保留目标；自动补图由 `embedding.ts` 注册 `job.onJobDone` 监听，在更新任务成功后刷新覆盖率并携带更新清单 ID 入队
4. 根目录移除与任务队列清理是显式顺序流程，不使用事件订阅隐式触发。
5. 设置项关闭收藏/标签功能时，设置页仍可调用公开的 `exitSpecialView` 退出失效视图；
   这是组件对设置变化的显式 UI 收敛，不涉及跨 store 私有状态写入。

## 组件调用约定

- 跨根搜索的结果依赖所有根的索引。更新或移除非当前根时同步刷新搜索，普通目录只响应当前根的变更。
- `App.vue` 在启动完成前暂存拖入路径，`actions.ts` 按收到顺序登记并入队扫描。`library.ts` 直接使用登记与移除结果更新列表，只有较新的路径检测结果可以覆盖当前状态。后端明确报告移除后清理失败时，界面移除目录并保留清理错误提示。
- 离线时保留根目录和当前视图，清空依赖磁盘的列表。重新检测时由后端同步运行时路径，前端再按可用性变化刷新目录、图片、收藏和跨根搜索。
- 灯箱按原图 URL 重置加载与缩放。更新列表或标签时，若原图未变，仅更新邻图预载。
- 标签保存会替换该图片的全部关联。读取失败与空列表分开处理，只有成功读到原有关联后才允许提交。

- 组件可读取多个 store 的公开状态用于渲染/派生计算。
- 组件需要改变多域状态时，调用 `stores/coordinator.ts`（或 `actions.ts` / `rootActions.ts`）的显式 action。
- 新增跨 store 流程时：先明确状态所有者，再在协调层实现流程并补充对应公开 action；
  不在组件里直接组合多个 store 的写操作。
