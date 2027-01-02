/**
 * 统一的设置 schema（对齐 image_browser 的 SETTINGS 设计，键名沿用 Imagin 现有命名）。
 *
 * 持久化在后端 SQLite settings 表（key-value，值统一存字符串）：
 *   - bool   : 存 'true'/'false'，读写为 boolean
 *   - number : 存字符串，读写为 number（按 min/max 收敛，按 precision 取整）
 *   - enum   : 存字符串，超出 values 时回退默认值
 *   - json   : 存 JSON 字符串，读写为对象
 *   - string : 其它
 */

export type SettingType = 'bool' | 'number' | 'enum' | 'string' | 'json'

export interface SettingSpec<T = unknown> {
  type: SettingType
  default: T
  /** enum 的合法取值 */
  values?: readonly string[]
  min?: number
  max?: number
  precision?: number
  /** 读写都会应用的额外规范化 */
  normalize?: (value: T) => T
}

/** json 型路径列表：只保留非空字符串并去重 */
function normalizePathList(value: unknown): string[] {
  if (!Array.isArray(value)) return []
  const result: string[] = []
  for (const item of value) {
    if (typeof item === 'string' && item !== '' && !result.includes(item)) result.push(item)
  }
  return result
}

/** json 型文件夹别名表：path -> 显示名（非空字符串） */
function normalizeAliasMap(value: unknown): Record<string, string> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return {}
  const result: Record<string, string> = {}
  for (const [path, alias] of Object.entries(value as Record<string, unknown>)) {
    if (!path || typeof alias !== 'string') continue
    const trimmed = alias.trim()
    if (trimmed) result[path] = trimmed
  }
  return result
}

/** 最近访问列表：最多保留 30 条 */
function normalizeRecentList(value: unknown): string[] {
  return normalizePathList(value).slice(0, 30)
}

export const SETTINGS = {
  // ---------- 浏览 / 卡片 ----------
  viewMode: { type: 'enum', default: 'masonry', values: ['masonry', 'grid'] },
  itemZoom: { type: 'number', default: 1.5, min: 0.5, max: 8, precision: 1 },
  zoomMax: { type: 'number', default: 2, min: 1, max: 8 },
  rememberZoom: { type: 'bool', default: false },
  cardNameMode: { type: 'enum', default: 'hover', values: ['none', 'hover', 'always'] },
  cardExtMode: { type: 'enum', default: 'none', values: ['none', 'hover', 'always'] },
  cardFavMode: { type: 'enum', default: 'none', values: ['none', 'hover', 'always'] },
  // 搜索命中信息浮层（来源标签、文件名、OCR 摘要）
  cardMatchMode: { type: 'enum', default: 'always', values: ['none', 'hover', 'always'] },
  // AI 语义搜索结果的相似度分数角标
  cardScoreMode: { type: 'enum', default: 'none', values: ['none', 'hover', 'always'] },
  lightboxWheelAction: { type: 'enum', default: 'zoom', values: ['zoom', 'navigate'] },
  // 灯箱 Ctrl+C 复制行为：file = 复制原文件；content = 复制图片内容（位图）
  lightboxCopyAction: { type: 'enum', default: 'file', values: ['file', 'content'] },

  // ---------- 外观 / 界面 ----------
  // 实际默认值由 theme.ts 按系统配色覆盖
  theme: { type: 'enum', default: 'dark', values: ['light', 'dark', 'black'] },
  // 暗色默认使用纯黑（AMOLED）：决定主界面切换亮暗色时进入 dark 还是 black
  darkDefaultBlack: { type: 'bool', default: false },
  accentColor: { type: 'string', default: 'blue' },
  // 界面语言：system = 跟随系统语言，其余为明确的语言代码
  language: { type: 'enum', default: 'system', values: ['system', 'zh-CN', 'en-US'] },
  animationsEnabled: { type: 'bool', default: true },
  // 关闭所有模糊效果（灯箱占位图与面板背景等）
  disableBlur: { type: 'bool', default: false },
  // false = 隐藏系统标题栏，由应用自绘；true = 使用系统原生标题栏
  nativeTitlebar: { type: 'bool', default: false },
  // 关闭主窗口时的行为：ask = 每次询问；close = 直接退出；minimizeToTray = 隐藏到系统托盘继续运行
  closeBehavior: {
    type: 'enum',
    default: 'ask',
    values: ['ask', 'close', 'minimizeToTray'],
  },
  // 退出时保存窗口大小、位置与最大化状态，下次启动时恢复
  rememberWindowState: { type: 'bool', default: true },
  sidebarCollapsed: { type: 'bool', default: false },

  // ---------- 文件夹（侧栏根目录） ----------
  // 是否在侧栏显示文件夹列表
  folderSectionVisible: { type: 'bool', default: true },
  // list = 全部列出；dropdown = 仅显示当前文件夹（点击展开下拉）；auto = 数量超过阈值时收起为下拉
  folderSectionMode: { type: 'enum', default: 'list', values: ['list', 'dropdown', 'auto'] },
  folderAutoCollapseCount: { type: 'number', default: 3, min: 1, max: 20, precision: 0 },
  rootSortMode: {
    type: 'enum',
    default: 'manual',
    values: ['manual', 'name', 'addedAt', 'imageCount', 'recent'],
  },
  // 手动排序（按根目录路径记录，移除后再添加仍保留位置）
  rootOrder: { type: 'json', default: [], normalize: normalizePathList },
  // 置顶的根目录路径
  rootPinned: { type: 'json', default: [], normalize: normalizePathList },
  // 应用内显示名（按根目录路径记录，不改磁盘上的文件夹名）
  rootAliases: { type: 'json', default: {}, normalize: normalizeAliasMap },
  // 最近访问顺序（最新在前，用于“按最近访问”排序）
  rootRecent: { type: 'json', default: [], normalize: normalizeRecentList },

  // ---------- 收藏 / 标签 ----------
  favoritesEnabled: { type: 'bool', default: true },
  tagsEnabled: { type: 'bool', default: true },

  ocrEnabled: { type: 'bool', default: false },
  ocrAutoAfterUpdate: { type: 'bool', default: false },
  ocrMinConfidence: { type: 'number', default: 50, min: 0, max: 100, precision: 0 },
  ocrThreads: { type: 'number', default: 2, min: 1, max: 4, precision: 0 },

  // ---------- 语义搜图 ----------
  embeddingEnabled: { type: 'bool', default: false },
  embeddingProfileId: { type: 'string', default: '' },
  embeddingAutoAfterUpdate: { type: 'bool', default: false },
  // 语义搜图设置页的展示模式：simple = 只显示首次配置必要项；advanced = 全部参数与授权
  embeddingSetupMode: { type: 'enum', default: 'simple', values: ['simple', 'advanced'] },
  rerankEnabled: { type: 'bool', default: false },
  rerankProfileId: { type: 'string', default: '' },
  rerankMode: { type: 'enum', default: 'off', values: ['off', 'manual', 'auto'] },
  embeddingMemoryMiB: { type: 'number', default: 512, min: 64, max: 4096, precision: 0 },
  embeddingConcurrency: { type: 'number', default: 2, min: 1, max: 8, precision: 0 },
  semanticTopK: { type: 'number', default: 60, min: 10, max: 200, precision: 0 },
  rerankTopK: { type: 'number', default: 30, min: 5, max: 50, precision: 0 },
  embeddingQueryCacheSize: { type: 'number', default: 128, min: 0, max: 512, precision: 0 },

  // ---------- 缓存（对应后端 CacheSettings 的 thumbWidth / thumbQuality / decodeMemoryBudgetMb） ----------
  thumbWidth: { type: 'number', default: 512, min: 64, max: 4096 },
  thumbQuality: { type: 'number', default: 80, min: 1, max: 100 },
  // 图片解码内存预算（MB）：并行解码按估算峰值内存占用许用，超出后排队等待
  decodeMemoryBudgetMb: { type: 'number', default: 1024, min: 64, max: 16384 },

  // ---------- 开发者选项 ----------
  devOptions: { type: 'bool', default: false },
  // 语义搜图质量验证工具：显示验证状态与「导入质量验证」入口（开启开发者选项时默认启用）
  embeddingVerificationTools: { type: 'bool', default: false },
  // 灯箱缩放：默认与原写死的常量一致（0.5 / 8 / 1.2）
  lightboxZoomMin: { type: 'number', default: 0.5, min: 0.1, max: 100, precision: 1 },
  lightboxZoomMax: { type: 'number', default: 8, min: 0.1, max: 100, precision: 1 },
  lightboxZoomStep: { type: 'number', default: 1.2, min: 1.01, max: 2, precision: 2 },
  // 图片加载与预加载策略
  imageBufferLazy: { type: 'bool', default: true },
  imagePreload: { type: 'number', default: 900, min: 0, max: 3000 },
  imageTallCap: { type: 'bool', default: true },
  // 灯箱在当前图片前、后各预载的原图数，0 关闭预载。
  lightboxPreloadRadius: { type: 'number', default: 2, min: 0, max: 2, precision: 0 },
  lightboxDeferPreload: { type: 'bool', default: false },
  // 图片压缩（缩略图 WebP 生成）策略
  thumbFilter: {
    type: 'enum',
    default: 'triangle',
    values: ['triangle', 'catmullrom', 'lanczos3'],
  },
  // 原图宽度不超过缩略图宽度且文件不超过该字节数时跳过压缩、直接显示原图（0 = 不跳过）
  thumbSkipMaxBytes: { type: 'number', default: 0, min: 0, max: 16777216 },
  // 目录扫描：跳过以 . 开头的文件夹与带系统隐藏属性的文件夹（.imagin_cache 始终排除）
  scanExcludeHidden: { type: 'bool', default: true },

  // ---------- 更新 ----------
  // 启动时及按设定时机自动检测 GitHub Release 是否有新版本
  autoCheckUpdates: { type: 'bool', default: true },
  // 自动检查时机：仅启动时 / 每小时 / 每 3 小时 / 每 6 小时 / 每 12 小时 / 每天 / 每周 / 每月
  updateCheckInterval: {
    type: 'enum',
    default: 'daily',
    values: [
      'startup',
      'hourly',
      'every3h',
      'every6h',
      'every12h',
      'daily',
      'weekly',
      'monthly',
    ],
  },
  // 更新方式：release = 跳转发布页；inApp = 应用内下载并安装（不可用时自动回退到发布页）
  updateMode: { type: 'enum', default: 'release', values: ['release', 'inApp'] },
} as const satisfies Record<string, SettingSpec>

export type SettingKey = keyof typeof SETTINGS

export type SettingValue<K extends SettingKey> =
  (typeof SETTINGS)[K] extends { type: 'enum'; values: readonly (infer V)[] }
    ? V
    : (typeof SETTINGS)[K] extends { type: 'bool' }
      ? boolean
      : (typeof SETTINGS)[K] extends { type: 'number' }
        ? number
        : (typeof SETTINGS)[K] extends { type: 'json' }
          ? unknown
          : string

export type SettingSpecOf<K extends SettingKey> = SettingSpec<SettingValue<K>>

// ---------- 缩放常量（原位于 stores/preferences.ts） ----------

/** 缩放滑块最小值（对齐 image_browser：0.5×） */
export const ZOOM_MIN = 0.5
/** 默认缩放值（对齐 image_browser：1.5×，对应基准列宽约 133 px） */
export const DEFAULT_ZOOM = 1.5
/** 缩放滑块最大值的可配置范围 */
export const ZOOM_MAX_MIN = 1
export const ZOOM_MAX_MAX = 8
export const DEFAULT_ZOOM_MAX = 2
/** 列数计算基准：列宽目标 = COLUMN_BASE_WIDTH / zoom */
export const COLUMN_BASE_WIDTH = 200

// ---------- 设置界面分组 ----------

export type SettingsSection =
  | 'theme'
  | 'interface'
  | 'folders'
  | 'grid'
  | 'card'
  | 'lightbox'
  | 'shortcuts'
  | 'cache'
  | 'ocr'
  | 'embedding'
  | 'favorites'
  | 'tags'
  | 'dev-options'
  | 'about'
