export interface AppInfo {
  version: string
  protocolBase: string
}

/** 后端返回的结构化错误：前端按 code 映射本地化文案，detail 为可选原始细节 */
export interface BackendError {
  code: string
  detail?: string
}

export interface RootInfo {
  id: number
  path: string
  name: string
  imageCount: number
  thumbCount: number
  addedAt: number
  /** 文件夹路径当前是否可访问（移动硬盘/网络盘断开、目录被移动时为 false） */
  available: boolean
}

export interface ImageItem {
  matched?: 'ocr' | 'filename' | 'both'
  snippet?: string | null
  /** 所属根目录 id（跨根目录搜索时结果可能来自不同根） */
  rootId: number
  rel: string
  name: string
  ext: string
  size: number
  mtime: number
  /** 修改时间在毫秒内的纳秒余数，与 mtime、size 一起构成原图缓存版本 */
  mtimeRemNs: number
  width: number | null
  height: number | null
  hasThumb: boolean
  /** 缩略图版本号（缓存生成/重建时间）；hasThumb 为 false 时为 0 */
  thumbVersion: number
}

export interface FolderInfo {
  rel: string
  name: string
  count: number
}

export interface TagInfo {
  id: number
  name: string
  count: number
  createdAt: number
}

/** 缓存维护模式：更新索引 / 重建缓存 / 扫描缓存 / 清理缓存 */
export type OcrMode = 'ocr' | 'ocr-rebuild' | 'ocr-clear'
export type CacheJobMode = 'update' | 'rebuild' | 'scan-cache' | 'clean' | OcrMode

export interface OcrModel {
  installed: boolean
  downloading: boolean
  downloaded: number
  total: number
}

export interface OcrStats {
  recognized: number
  withText: number
  pending: number
  failed: number
}

export interface OcrDocument {
  text: string
  profile: string
  recognizedAt: number
}

export interface RunningJob {
  rootId: number
  mode: CacheJobMode
  phase: string
}

export interface JobProgress {
  rootId: number
  phase: string
  mode: CacheJobMode
  total: number
  processed: number
  succeeded: number
  failed: number
  /** 按小图跳过策略未生成缩略图的任务数（属于 processed/total 的一部分） */
  thumbSkipped: number
  /** 增量扫描中未变化的源文件数（不计入 total/processed） */
  unchanged: number
  added: number
  updated: number
  removed: number
  cleanedThumbs: number
  scanErrors: number
  elapsedMs: number
}

export interface JobDone {
  rootId: number
  mode: CacheJobMode
  cancelled: boolean
  error: BackendError | null
  total: number
  processed: number
  succeeded: number
  failed: number
  /** 按小图跳过策略未生成缩略图的任务数（属于 processed/total 的一部分） */
  thumbSkipped: number
  /** 增量扫描中未变化的源文件数（不计入 total/processed） */
  unchanged: number
  added: number
  updated: number
  removed: number
  cleanedThumbs: number
  scanErrors: number
  scanComplete: boolean
  scanErrorSamples: string[]
  elapsedMs: number
}

export interface LibraryChanged {
  rootId: number
}

export interface UpdateCheckResult {
  currentVersion: string
  /** 远端最新版本（tag 去掉前缀 v）；远端暂无 Release 时为 null */
  latestVersion: string | null
  /** 远端 Release 的原始 tag（如 v0.2.0） */
  latestTag: string | null
  updateAvailable: boolean
  releaseName: string | null
  /** Release 页面链接；暂无 Release 时指向仓库 Releases 列表页 */
  releaseUrl: string
  publishedAt: string | null
}
