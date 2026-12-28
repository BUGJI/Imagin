import type { SettingKey, SettingsSection } from '../../types/settings'
import {
  SHORTCUTS,
  formatShortcutText,
  shortcutSearchKeywords,
  type ShortcutId,
} from './shortcuts.ts'

/** 设置页一级分组名称（导航与搜索结果共用） */
export const SETTINGS_GROUPS = {
  appearance: '外观',
  browse: '浏览与缓存',
  extensions: '扩展',
} as const

export type SettingsGroupId = keyof typeof SETTINGS_GROUPS

export interface SettingsPageInfo {
  label: string
  group: SettingsGroupId | null
}

/** 设置页面名称与所属分组（导航与搜索结果共用） */
export const SETTINGS_PAGES: Record<SettingsSection, SettingsPageInfo> = {
  theme: { label: '主题', group: 'appearance' },
  interface: { label: '界面', group: 'appearance' },
  folders: { label: '文件夹与侧栏', group: 'appearance' },
  grid: { label: '网格', group: 'appearance' },
  card: { label: '卡片', group: 'appearance' },
  lightbox: { label: '灯箱', group: 'browse' },
  shortcuts: { label: '快捷键', group: 'browse' },
  cache: { label: '缓存', group: 'browse' },
  favorites: { label: '收藏', group: 'extensions' },
  tags: { label: '标签', group: 'extensions' },
  'dev-options': { label: '开发者选项', group: null },
  about: { label: '关于', group: null },
}

/** 搜索索引键：界面设置项或快捷键速查条目 */
export type SettingsSearchKey = SettingKey | ShortcutId

export interface SettingsSearchEntry {
  key: SettingsSearchKey
  section: SettingsSection
  label: string
  desc?: string
  keywords?: readonly string[]
}

/** 快捷键速查条目同步进入搜索索引，关键词自动收录键名与组合写法 */
const SHORTCUT_SEARCH_ENTRIES: readonly SettingsSearchEntry[] = SHORTCUTS.map((item) => ({
  key: item.id,
  section: 'shortcuts',
  label: item.label,
  desc: item.desc
    ? `${formatShortcutText(item)} · ${item.desc}`
    : formatShortcutText(item),
  keywords: ['快捷键', '快捷键速查', ...shortcutSearchKeywords(item), ...(item.keywords ?? [])],
}))

/**
 * 设置搜索索引：覆盖设置面板中所有可操作项（不含仅内部使用的排序 / 别名 json 键）
 * 以及快捷键页的速查条目。
 * label 与页面上的行标签保持一致；keywords 用来收录用户可能想到的口语或近义词。
 */
export const SETTINGS_SEARCH_INDEX: readonly SettingsSearchEntry[] = [
  // ---------- 主题 ----------
  {
    key: 'theme',
    section: 'theme',
    label: '界面明暗',
    desc: '切换亮色 / 暗色主题',
    keywords: ['主题', '主题模式', '亮色', '暗色', '深色', '浅色', '夜间', '白天', '黑色', '模式'],
  },
  {
    key: 'darkDefaultBlack',
    section: 'theme',
    label: '暗色默认使用纯黑',
    desc: '开启后，在主界面切换亮暗色时进入纯黑（AMOLED）；关闭时进入暗色',
    keywords: ['主题', '深色', '暗色', '纯黑', '黑色', 'AMOLED', 'OLED', '夜间', '省电'],
  },
  {
    key: 'accentColor',
    section: 'theme',
    label: '界面强调色',
    desc: '选择预设强调色或自定义颜色',
    keywords: ['主题色', '主色', '强调色', '配色', '颜色', '色调', '自定义'],
  },

  // ---------- 界面 ----------
  {
    key: 'animationsEnabled',
    section: 'interface',
    label: '界面动画',
    desc: '关闭后停用界面过渡与动画效果',
    keywords: ['动画', '动效', '过渡', '速度', '外观'],
  },
  {
    key: 'disableBlur',
    section: 'interface',
    label: '关闭所有模糊',
    desc: '关闭灯箱占位图与面板背景的模糊效果',
    keywords: ['模糊', '毛玻璃', '背景', 'blur', '外观'],
  },
  {
    key: 'nativeTitlebar',
    section: 'interface',
    label: '使用原生标题栏',
    desc: '关闭时使用自绘标题栏',
    keywords: ['标题栏', '窗口', '系统标题栏', '原生', '边框'],
  },
  {
    key: 'rememberWindowState',
    section: 'interface',
    label: '记住窗口状态',
    desc: '退出时保存窗口大小、位置与最大化状态，下次启动时恢复',
    keywords: [
      '窗口',
      '窗口大小',
      '窗口位置',
      '大小',
      '尺寸',
      '位置',
      '最大化',
      '窗口状态',
      '记忆',
      '记住',
      '恢复',
      '界面',
    ],
  },
  {
    key: 'closeBehavior',
    section: 'interface',
    label: '关闭主窗口时',
    desc: '询问 / 直接关闭 / 最小化到托盘',
    keywords: [
      '关闭',
      '退出',
      '托盘',
      '系统托盘',
      '最小化',
      '常驻',
      '后台',
      '询问',
      '窗口',
    ],
  },
  {
    key: 'sidebarCollapsed',
    section: 'interface',
    label: '折叠侧栏',
    desc: '折叠左侧边栏',
    keywords: ['侧栏', '侧边栏', '边栏', '左边栏', '折叠', '收起', '展开'],
  },
  // ---------- 文件夹与侧栏 ----------
  {
    key: 'folderSectionVisible',
    section: 'folders',
    label: '显示文件夹',
    desc: '关闭后隐藏侧栏的文件夹列表',
    keywords: ['文件夹', '根目录', '目录', '侧栏', '显示', '隐藏'],
  },
  {
    key: 'scanExcludeHidden',
    section: 'folders',
    label: '排除隐藏文件夹',
    desc: '跳过以 . 开头或带隐藏属性的文件夹',
    keywords: ['隐藏', '隐藏文件', '隐藏文件夹', '点文件', '扫描', '排除', '跳过', '目录'],
  },
  {
    key: 'folderSectionMode',
    section: 'folders',
    label: '文件夹显示方式',
    desc: '全部列出 / 仅当前文件夹（下拉）/ 自动（超过阈值时下拉）',
    keywords: ['文件夹', '根目录', '目录', '列表', '下拉', '自动', '显示方式'],
  },
  {
    key: 'folderAutoCollapseCount',
    section: 'folders',
    label: '自动收起阈值',
    desc: '文件夹数量超过该值时收起为下拉',
    keywords: ['文件夹', '自动', '收起', '阈值', '数量', '下拉'],
  },
  {
    key: 'rootSortMode',
    section: 'folders',
    label: '文件夹排序',
    desc: '手动 / 按名称 / 按添加时间 / 按图片数量 / 按最近访问',
    keywords: ['文件夹', '根目录', '排序', '顺序', '名称', '添加时间', '图片数量', '最近访问'],
  },

  // ---------- 网格 ----------
  {
    key: 'viewMode',
    section: 'grid',
    label: '浏览模式',
    desc: '瀑布流或正方形网格',
    keywords: ['瀑布流', '网格', '视图', '模式', '布局', '显示方式'],
  },
  {
    key: 'itemZoom',
    section: 'grid',
    label: '卡片缩放',
    desc: '值越大卡片越小，列宽约 200 / 缩放 px',
    keywords: ['缩放', '卡片大小', '图片大小', '列宽', '尺寸', '排列'],
  },
  {
    key: 'zoomMax',
    section: 'grid',
    label: '缩放滑块最大值',
    desc: '缩放滑块可达到的最大值',
    keywords: ['缩放', '滑块', '最大值', '上限', '范围'],
  },
  {
    key: 'rememberZoom',
    section: 'grid',
    label: '记忆缩放',
    desc: '记住上次使用的卡片缩放',
    keywords: ['记忆', '记住', '缩放', '保存'],
  },

  // ---------- 卡片 ----------
  {
    key: 'cardNameMode',
    section: 'card',
    label: '卡片文件名',
    desc: '隐藏 / 悬停 / 常显',
    keywords: ['文件名', '名称', '卡片', '显示', '隐藏', '悬停', '常显', '标签'],
  },
  {
    key: 'cardExtMode',
    section: 'card',
    label: '格式角标',
    desc: '隐藏 / 悬停 / 常显',
    keywords: ['格式', '角标', '后缀', '扩展名', '扩展', '卡片', '显示', '隐藏', '悬停', '常显'],
  },
  {
    key: 'cardFavMode',
    section: 'card',
    label: '收藏按钮',
    desc: '隐藏 / 悬停 / 常显',
    keywords: ['收藏', '星标', '星', '按钮', '卡片', '显示', '隐藏', '悬停', '常显'],
  },

  // ---------- 灯箱 ----------
  {
    key: 'lightboxWheelAction',
    section: 'lightbox',
    label: '滚轮行为',
    desc: '缩放图片 / 切换图片',
    keywords: ['滚轮', '鼠标', '滚轮缩放', '切换', '灯箱', '预览', '大图'],
  },
  {
    key: 'lightboxZoomMin',
    section: 'lightbox',
    label: '最小缩放倍数',
    desc: '1 = 恰好适配窗口',
    keywords: ['灯箱', '缩放', '最小', '倍数', '下限', '预览'],
  },
  {
    key: 'lightboxZoomMax',
    section: 'lightbox',
    label: '最大缩放倍数',
    desc: '灯箱中可放大的最大倍数',
    keywords: ['灯箱', '缩放', '最大', '倍数', '上限', '预览'],
  },
  {
    key: 'lightboxZoomStep',
    section: 'lightbox',
    label: '每档缩放倍率',
    desc: '如 1.2 = 每次放大 20%',
    keywords: ['灯箱', '缩放', '步进', '倍率', '每档', '档位', '增量'],
  },

  // ---------- 缓存 ----------
  {
    key: 'thumbWidth',
    section: 'cache',
    label: '缩略图最大宽度',
    desc: '原图超过该宽度时等比缩小',
    keywords: ['缩略图', '缓存', '宽度', '尺寸', '清晰度', '最大宽度', '预览'],
  },
  {
    key: 'thumbQuality',
    section: 'cache',
    label: 'WebP 编码质量',
    desc: '数值越低体积越小',
    keywords: ['缩略图', 'WebP', '质量', '清晰度', '压缩', '体积', '画质', '编码'],
  },
  {
    key: 'decodeMemoryBudgetMb',
    section: 'cache',
    label: '解码内存预算',
    desc: '并行解码缩略图时估算的峰值内存上限，超出后排队等待',
    keywords: ['内存', '预算', '解码', '并发', '性能', '内存占用', 'MB', '缩略图'],
  },

  // ---------- 快捷键 ----------
  {
    key: 'lightboxCopyAction',
    section: 'shortcuts',
    label: '灯箱 Ctrl+C',
    desc: '复制原文件或图片内容（位图）',
    keywords: [
      '快捷键',
      '复制',
      'Ctrl+C',
      '剪贴板',
      '复制图片内容',
      '图片内容',
      '内容',
      '位图',
      '像素',
      '复制原文件',
      '原文件',
      '文件',
      '粘贴',
    ],
  },
  ...SHORTCUT_SEARCH_ENTRIES,

  // ---------- 收藏 / 标签 ----------
  {
    key: 'favoritesEnabled',
    section: 'favorites',
    label: '收藏功能',
    desc: '启用或停用收藏功能',
    keywords: ['收藏', '星标', '功能', '启用', '停用', '开关'],
  },
  {
    key: 'tagsEnabled',
    section: 'tags',
    label: '标签功能',
    desc: '启用或停用标签功能',
    keywords: ['标签', 'tag', '功能', '启用', '停用', '开关'],
  },

  // ---------- 开发者选项 ----------
  {
    key: 'devOptions',
    section: 'dev-options',
    label: '启用开发者选项',
    desc: '开启后可调整高级性能与调试参数',
    keywords: ['开发者', '开发', '高级', '调试', '选项', '性能'],
  },
  {
    key: 'imageBufferLazy',
    section: 'dev-options',
    label: '缓冲区图片懒加载',
    desc: '仅加载缓冲区附近的图片',
    keywords: ['懒加载', '缓冲区', '图片加载', '加载', '预加载', '性能'],
  },
  {
    key: 'imagePreload',
    section: 'dev-options',
    label: '预加载距离',
    desc: '当前视口外提前加载的像素距离',
    keywords: ['预加载', '距离', '缓冲', '提前加载', '加载', '性能', 'px'],
  },
  {
    key: 'imageTallCap',
    section: 'dev-options',
    label: '卡片比例限制',
    desc: '限制极端长宽比',
    keywords: ['长图', '比例', '长宽比', '限制', '卡片', '拉伸', '极端'],
  },
  {
    key: 'thumbFilter',
    section: 'dev-options',
    label: '缩放算法',
    desc: '三角（最快）/ Catmull-Rom（均衡）/ Lanczos3（最清晰）',
    keywords: ['缩略图', '缩放算法', '算法', '插值', '滤波', 'Lanczos', '画质', '压缩', '性能'],
  },
  {
    key: 'thumbSkipMaxBytes',
    section: 'dev-options',
    label: '小图跳过压缩上限',
    desc: '不超过缩略图宽度且文件小于该值时直接显示原图（0 = 不跳过）',
    keywords: ['小图', '跳过', '压缩', '阈值', '上限', '大小', '原图', '缩略图'],
  },

  // ---------- 关于 / 更新 ----------
  {
    key: 'autoCheckUpdates',
    section: 'about',
    label: '自动检查更新',
    desc: '启动时及按设定时机自动检测 GitHub Release 是否有新版本',
    keywords: [
      '更新',
      '升级',
      '版本',
      '新版本',
      '自动更新',
      '自动检测',
      '检查更新',
      'Release',
      'GitHub',
      '关于',
    ],
  },
  {
    key: 'updateCheckInterval',
    section: 'about',
    label: '检测时机',
    desc: '自动检查更新的时间间隔：仅启动时、每小时 / 每 3、6、12 小时、每天、每周或每月',
    keywords: [
      '检测时机',
      '检查时机',
      '检查频率',
      '更新频率',
      '检测间隔',
      '检查间隔',
      '多久检查',
      '定时',
      '每小时',
      '每天',
      '每周',
      '每月',
      '仅启动时',
      '自动检查',
      '更新',
      '升级',
    ],
  },
  {
    key: 'updateMode',
    section: 'about',
    label: '更新方式',
    desc: '发现新版本后：跳转发布页，或在应用内下载并安装更新（失败时自动回退到发布页）',
    keywords: [
      '更新方式',
      '更新模式',
      '应用内更新',
      '应用内',
      '跳转发布页',
      '发布页',
      '下载安装',
      '自动更新',
      '更新',
      '升级',
    ],
  },
]

export interface SettingSearchResult {
  entry: SettingsSearchEntry
  pageLabel: string
  groupLabel: string
  score: number
}

/**
 * 搜索设置：按空白分词，所有词都需命中（名称 / 描述 / 关键词 / 页面 / 分组 / 键名）。
 * 结果按匹配权重降序排列：名称完全匹配 > 前缀 > 包含，其次关键词与描述。
 */
export function searchSettings(rawQuery: string, limit = 30): SettingSearchResult[] {
  const query = rawQuery.trim().toLowerCase()
  if (!query) return []
  const tokens = Array.from(new Set(query.split(/\s+/).filter(Boolean)))
  const results: SettingSearchResult[] = []

  for (const entry of SETTINGS_SEARCH_INDEX) {
    const page = SETTINGS_PAGES[entry.section]
    const groupLabel = page.group ? SETTINGS_GROUPS[page.group] : ''
    const label = entry.label.toLowerCase()
    const desc = entry.desc?.toLowerCase() ?? ''
    const pageLabel = page.label.toLowerCase()
    const group = groupLabel.toLowerCase()
    const key = entry.key.toLowerCase()
    const keywords = (entry.keywords ?? []).map((keyword) => keyword.toLowerCase())
    const haystack = [label, desc, keywords.join(' '), pageLabel, group, key].join('\n')
    if (!tokens.every((token) => haystack.includes(token))) continue

    let score = 0
    if (label === query) score += 120
    else if (label.startsWith(query)) score += 80
    else if (label.includes(query)) score += 50

    for (const keyword of keywords) {
      if (keyword === query) score += 40
      else if (keyword.startsWith(query)) score += 25
      else if (keyword.includes(query)) score += 15
    }

    if (desc.includes(query)) score += 10
    if (pageLabel.includes(query)) score += 8
    if (group.includes(query)) score += 5
    if (key.includes(query)) score += 6

    for (const token of tokens) {
      if (label.includes(token)) score += 12
      else if (keywords.some((keyword) => keyword.includes(token))) score += 6
      else if (desc.includes(token) || pageLabel.includes(token) || group.includes(token)) score += 3
    }

    results.push({ entry, pageLabel: page.label, groupLabel, score })
  }

  results.sort((a, b) => b.score - a.score)
  return results.slice(0, limit)
}
