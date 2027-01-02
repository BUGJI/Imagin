import { computed } from 'vue'

import { t, te, tList } from '../../i18n'
import type { SettingKey, SettingsSection } from '../../types/settings'
import {
  SHORTCUTS,
  shortcutLabel,
  shortcutDesc,
  shortcutKeywords,
  shortcutSearchKeywords,
} from './shortcuts'

/** 设置页一级分组（名称随当前语言变化） */
export const SETTINGS_GROUP_IDS = ['appearance', 'browse', 'library'] as const

export type SettingsGroupId = (typeof SETTINGS_GROUP_IDS)[number]

export interface SettingsPageInfo {
  group: SettingsGroupId | null
}

/** 分组内的声明顺序即导航顺序，搜索路径共用这份目录。 */
export const SETTINGS_PAGES: Record<SettingsSection, SettingsPageInfo> = {
  theme: { group: 'appearance' },
  interface: { group: 'appearance' },
  grid: { group: 'browse' },
  card: { group: 'browse' },
  lightbox: { group: 'browse' },
  shortcuts: { group: 'browse' },
  folders: { group: 'library' },
  favorites: { group: 'library' },
  tags: { group: 'library' },
  cache: { group: 'library' },
  ocr: { group: 'library' },
  embedding: { group: 'library' },
  'dev-options': { group: null },
  about: { group: null },
}

export function settingsGroupLabel(group: SettingsGroupId): string {
  return t(`settings.groups.${group}`)
}

export function settingsPageLabel(section: SettingsSection): string {
  return t(`settings.pages.${section}`)
}

export interface SettingsSearchEntry {
  key: SettingKey | string
  section: SettingsSection
  label: string
  desc?: string
  keywords?: readonly string[]
}

type SettingsSearchKey = SettingKey | string

/** 搜索索引键：界面设置项或快捷键速查条目 */
export type SettingsSearchKeyType = SettingsSearchKey

interface SettingSearchDefinition {
  key: SettingKey | 'minSimilarity'
  section: SettingsSection
}

/** 设置搜索覆盖的界面设置项（不含仅内部使用的排序 / 别名 json 键） */
const SETTING_SEARCH_DEFS: readonly SettingSearchDefinition[] = [
  // ---------- 主题 ----------
  { key: 'theme', section: 'theme' },
  { key: 'darkDefaultBlack', section: 'theme' },
  { key: 'accentColor', section: 'theme' },

  // ---------- 界面 ----------
  { key: 'language', section: 'interface' },
  { key: 'animationsEnabled', section: 'interface' },
  { key: 'disableBlur', section: 'interface' },
  { key: 'sidebarCollapsed', section: 'interface' },
  { key: 'nativeTitlebar', section: 'interface' },
  { key: 'rememberWindowState', section: 'interface' },
  { key: 'closeBehavior', section: 'interface' },

  // ---------- 文件夹与侧栏 ----------
  { key: 'folderSectionVisible', section: 'folders' },
  { key: 'folderSectionMode', section: 'folders' },
  { key: 'folderAutoCollapseCount', section: 'folders' },
  { key: 'rootSortMode', section: 'folders' },
  { key: 'scanExcludeHidden', section: 'folders' },

  // ---------- 网格 ----------
  { key: 'viewMode', section: 'grid' },
  { key: 'imageTallCap', section: 'grid' },
  { key: 'itemZoom', section: 'grid' },
  { key: 'zoomMax', section: 'grid' },
  { key: 'rememberZoom', section: 'grid' },

  // ---------- 卡片 ----------
  { key: 'cardNameMode', section: 'card' },
  { key: 'cardExtMode', section: 'card' },
  { key: 'cardFavMode', section: 'card' },
  { key: 'cardMatchMode', section: 'card' },
  { key: 'cardScoreMode', section: 'card' },

  // ---------- 灯箱 ----------
  { key: 'lightboxWheelAction', section: 'lightbox' },
  { key: 'lightboxPreloadRadius', section: 'lightbox' },
  { key: 'lightboxDeferPreload', section: 'lightbox' },
  { key: 'lightboxZoomMin', section: 'lightbox' },
  { key: 'lightboxZoomMax', section: 'lightbox' },
  { key: 'lightboxZoomStep', section: 'lightbox' },

  // ---------- 缓存 ----------
  { key: 'thumbWidth', section: 'cache' },
  { key: 'thumbQuality', section: 'cache' },
  { key: 'decodeMemoryBudgetMb', section: 'cache' },
  { key: 'ocrEnabled', section: 'ocr' },
  { key: 'ocrAutoAfterUpdate', section: 'ocr' },
  { key: 'ocrMinConfidence', section: 'ocr' },
  { key: 'ocrThreads', section: 'ocr' },
  { key: 'embeddingEnabled', section: 'embedding' },
  { key: 'embeddingSetupMode', section: 'embedding' },
  { key: 'embeddingProfileId', section: 'embedding' },
  { key: 'minSimilarity', section: 'embedding' },
  { key: 'embeddingAutoAfterUpdate', section: 'embedding' },
  { key: 'embeddingConcurrency', section: 'embedding' },
  { key: 'rerankEnabled', section: 'embedding' },
  { key: 'rerankMode', section: 'embedding' },
  { key: 'rerankProfileId', section: 'embedding' },

  // ---------- 快捷键 ----------
  { key: 'lightboxCopyAction', section: 'shortcuts' },

  // ---------- 收藏 / 标签 ----------
  { key: 'favoritesEnabled', section: 'favorites' },
  { key: 'tagsEnabled', section: 'tags' },

  // ---------- 开发者选项 ----------
  { key: 'devOptions', section: 'dev-options' },
  { key: 'embeddingVerificationTools', section: 'dev-options' },
  { key: 'imageBufferLazy', section: 'dev-options' },
  { key: 'imagePreload', section: 'dev-options' },
  { key: 'thumbFilter', section: 'dev-options' },
  { key: 'thumbSkipMaxBytes', section: 'dev-options' },
  { key: 'embeddingQueryCacheSize', section: 'dev-options' },
  { key: 'semanticTopK', section: 'dev-options' },
  { key: 'rerankTopK', section: 'dev-options' },
  { key: 'embeddingMemoryMiB', section: 'dev-options' },

  // ---------- 关于 / 更新 ----------
  { key: 'autoCheckUpdates', section: 'about' },
  { key: 'updateCheckInterval', section: 'about' },
  { key: 'updateMode', section: 'about' },
]

/** 生成当前语言下的设置搜索索引 */
export function getSettingsSearchIndex(): SettingsSearchEntry[] {
  const entries: SettingsSearchEntry[] = []
  for (const def of SETTING_SEARCH_DEFS) {
    const prefix = `settings.search.${def.key}`
    entries.push({
      key: def.key,
      section: def.section,
      label: t(`${prefix}.label`),
      desc: te(`${prefix}.desc`) ? t(`${prefix}.desc`) : undefined,
      keywords: tList(`${prefix}.keywords`),
    })
  }
  for (const item of SHORTCUTS) {
    entries.push({
      key: item.id,
      section: 'shortcuts',
      label: shortcutLabel(item),
      desc: shortcutDesc(item),
      keywords: [...shortcutKeywords(item), ...shortcutSearchKeywords(item)],
    })
  }
  return entries
}

export interface SettingSearchResult {
  entry: SettingsSearchEntry
  pageLabel: string
  groupLabel: string
  score: number
}

// 翻译和分词字段随语言变化重新生成，输入每个字符时只做匹配和排序。
const searchableSettings = computed(() =>
  getSettingsSearchIndex().map((entry) => {
    const page = SETTINGS_PAGES[entry.section]
    const pageLabel = settingsPageLabel(entry.section)
    const groupLabel = page.group ? settingsGroupLabel(page.group) : ''
    const label = entry.label.toLowerCase()
    const desc = entry.desc?.toLowerCase() ?? ''
    const pageKey = pageLabel.toLowerCase()
    const group = groupLabel.toLowerCase()
    const key = entry.key.toLowerCase()
    const keywords = (entry.keywords ?? []).map((keyword) => keyword.toLowerCase())
    const haystack = [label, desc, keywords.join(' '), pageKey, group, key].join('\n')
    return { entry, pageLabel, groupLabel, label, desc, pageKey, group, key, keywords, haystack }
  }),
)

/** 搜索设置。空白分隔的关键词均需命中，按名称、关键词和描述等字段评分。 */
export function searchSettings(rawQuery: string, limit = 30): SettingSearchResult[] {
  const query = rawQuery.trim().toLowerCase()
  if (!query) return []
  const tokens = Array.from(new Set(query.split(/\s+/).filter(Boolean)))
  const results: SettingSearchResult[] = []

  for (const row of searchableSettings.value) {
    const { entry, pageLabel, groupLabel, label, desc, pageKey, group, key, keywords, haystack } = row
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
    if (pageKey.includes(query)) score += 8
    if (group.includes(query)) score += 5
    if (key.includes(query)) score += 6

    for (const token of tokens) {
      if (label.includes(token)) score += 12
      else if (keywords.some((keyword) => keyword.includes(token))) score += 6
      else if (desc.includes(token) || pageKey.includes(token) || group.includes(token)) score += 3
    }

    results.push({ entry, pageLabel, groupLabel, score })
  }

  results.sort((a, b) => b.score - a.score)
  return results.slice(0, limit)
}
