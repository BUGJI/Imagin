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

export const SETTINGS = {
  // ---------- 浏览 / 卡片 ----------
  viewMode: { type: 'enum', default: 'masonry', values: ['masonry', 'grid'] },
  itemZoom: { type: 'number', default: 1.5, min: 0.5, max: 8, precision: 1 },
  zoomMax: { type: 'number', default: 2, min: 1, max: 8 },
  rememberZoom: { type: 'bool', default: false },
  cardNameMode: { type: 'enum', default: 'hover', values: ['none', 'hover', 'always'] },
  cardExtMode: { type: 'enum', default: 'none', values: ['none', 'hover', 'always'] },
  cardFavMode: { type: 'enum', default: 'none', values: ['none', 'hover', 'always'] },
  lightboxWheelAction: { type: 'enum', default: 'zoom', values: ['zoom', 'navigate'] },

  // ---------- 外观 / 界面 ----------
  // 实际默认值由 theme.ts 按系统配色覆盖
  theme: { type: 'enum', default: 'dark', values: ['light', 'dark', 'black'] },
  accentColor: { type: 'string', default: 'blue' },
  animationsEnabled: { type: 'bool', default: true },
  sidebarCollapsed: { type: 'bool', default: false },

  // ---------- 收藏 / 标签 ----------
  favoritesEnabled: { type: 'bool', default: true },
  tagsEnabled: { type: 'bool', default: true },

  // ---------- 缓存（对应后端 CacheSettings 的 thumbWidth / thumbQuality / workers） ----------
  thumbWidth: { type: 'number', default: 512, min: 64, max: 4096 },
  thumbQuality: { type: 'number', default: 80, min: 1, max: 100 },
  workers: { type: 'number', default: 0, min: 0, max: 64 },

  // ---------- 开发者选项 ----------
  devOptions: { type: 'bool', default: false },
  // 灯箱缩放：默认与原写死的常量一致（0.5 / 8 / 1.2）
  lightboxZoomMin: { type: 'number', default: 0.5, min: 0.1, max: 100, precision: 1 },
  lightboxZoomMax: { type: 'number', default: 8, min: 0.1, max: 100, precision: 1 },
  lightboxZoomStep: { type: 'number', default: 1.2, min: 1.01, max: 2, precision: 2 },
  // 图片加载与预加载策略
  imageBufferLazy: { type: 'bool', default: true },
  imagePreload: { type: 'number', default: 900, min: 0, max: 3000 },
  imageTallCap: { type: 'bool', default: true },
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
  | 'card'
  | 'cache'
  | 'tags'
  | 'dev-options'
  | 'about'

export const SETTINGS_SECTIONS: Array<{ key: SettingsSection; label: string }> = [
  { key: 'theme', label: '主题' },
  { key: 'interface', label: '界面' },
  { key: 'card', label: '网格与卡片' },
  { key: 'cache', label: '缓存' },
  { key: 'tags', label: '收藏与标签' },
  { key: 'dev-options', label: '开发者选项' },
  { key: 'about', label: '关于' },
]
