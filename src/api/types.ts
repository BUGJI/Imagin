export interface AppInfo {
  version: string
  protocolBase: string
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
  /** 所属根目录 id（跨根目录搜索时结果可能来自不同根） */
  rootId: number
  rel: string
  name: string
  ext: string
  size: number
  mtime: number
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

export type ThumbFilter = 'triangle' | 'catmullrom' | 'lanczos3'

/** 缓存维护模式：更新索引 / 重建缓存 / 扫描缓存 / 清理缓存 */
export type CacheJobMode = 'update' | 'rebuild' | 'scan-cache' | 'clean'

export interface CacheSettings {
  thumbWidth: number
  thumbQuality: number
  decodeMemoryBudgetMb: number
  thumbFilter: ThumbFilter
  thumbSkipMaxBytes: number
  scanExcludeHidden: boolean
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
  error: string | null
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
