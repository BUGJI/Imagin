import { t, te, tList } from '../../i18n'

/** 快捷键组合：join = 'plus' 时键帽间显示 +，默认紧挨显示（如 ← →） */
export interface ShortcutCombo {
  keys: readonly string[]
  join?: 'plain' | 'plus'
}

/** 非键盘操作，如“双击” */
export interface ShortcutText {
  textKey: string
}

export type ShortcutDisplay = ShortcutCombo | ShortcutText

export type ShortcutGroupId = 'lightbox' | 'gallery'

export interface ShortcutGroup {
  id: ShortcutGroupId
}

export const SHORTCUT_GROUPS: readonly ShortcutGroup[] = [
  { id: 'lightbox' },
  { id: 'gallery' },
]

export interface ShortcutItem<Id extends string = string> {
  id: Id
  group: ShortcutGroupId
  /** 多个备选写法之间的分隔符：'or' 显示“或”，'slash' 显示“/” */
  separator?: 'or' | 'slash'
  shortcuts: readonly ShortcutDisplay[]
}

/**
 * 快捷键速查数据：页面渲染与设置搜索共用同一份定义。
 * 修改按键行为时请同步更新此处，避免页面说明与实际处理不一致。
 */
const SHORTCUTS_DEF = [
  // ---------- 灯箱 ----------
  {
    id: 'shortcut-lightbox-prev-next',
    group: 'lightbox',
    shortcuts: [{ keys: ['←', '→'] }],
  },
  {
    id: 'shortcut-lightbox-close',
    group: 'lightbox',
    shortcuts: [{ keys: ['Esc'] }],
  },
  {
    id: 'shortcut-lightbox-zoom-in',
    group: 'lightbox',
    shortcuts: [{ keys: ['+', '='] }],
  },
  {
    id: 'shortcut-lightbox-zoom-out',
    group: 'lightbox',
    shortcuts: [{ keys: ['-'] }],
  },
  {
    id: 'shortcut-lightbox-reset',
    group: 'lightbox',
    shortcuts: [{ keys: ['0'] }, { textKey: 'shortcuts.doubleClick' }],
  },
  {
    id: 'shortcut-lightbox-info',
    group: 'lightbox',
    shortcuts: [{ keys: ['I'] }],
  },
  {
    id: 'shortcut-lightbox-favorite',
    group: 'lightbox',
    shortcuts: [{ keys: ['S'] }],
  },
  {
    id: 'shortcut-lightbox-copy',
    group: 'lightbox',
    shortcuts: [{ keys: ['Ctrl', 'C'], join: 'plus' }],
  },
  {
    id: 'shortcut-lightbox-copy-path',
    group: 'lightbox',
    shortcuts: [{ keys: ['Ctrl', 'Shift', 'C'], join: 'plus' }],
  },

  // ---------- 图库与卡片 ----------
  {
    id: 'shortcut-gallery-move',
    group: 'gallery',
    shortcuts: [{ keys: ['←', '↑', '↓', '→'] }],
  },
  {
    id: 'shortcut-gallery-home-end',
    group: 'gallery',
    shortcuts: [{ keys: ['Home', 'End'] }],
  },
  {
    id: 'shortcut-gallery-page',
    group: 'gallery',
    shortcuts: [{ keys: ['PageUp', 'PageDown'] }],
  },
  {
    id: 'shortcut-gallery-open',
    group: 'gallery',
    shortcuts: [{ keys: ['Enter'] }, { keys: ['Space'] }],
  },
  {
    id: 'shortcut-gallery-favorite',
    group: 'gallery',
    shortcuts: [{ keys: ['S'] }],
  },
  {
    id: 'shortcut-gallery-copy',
    group: 'gallery',
    shortcuts: [{ keys: ['Ctrl', 'C'], join: 'plus' }],
  },
  {
    id: 'shortcut-gallery-copy-path',
    group: 'gallery',
    shortcuts: [{ keys: ['Ctrl', 'Shift', 'C'], join: 'plus' }],
  },
  {
    id: 'shortcut-gallery-focus-search',
    group: 'gallery',
    shortcuts: [{ keys: ['Ctrl', 'F'], join: 'plus' }],
  },
  {
    id: 'shortcut-gallery-search',
    group: 'gallery',
    separator: 'slash',
    shortcuts: [{ keys: ['Enter'] }, { keys: ['Esc'] }],
  },
] as const satisfies readonly ShortcutItem[]

export type ShortcutId = (typeof SHORTCUTS_DEF)[number]['id']

export const SHORTCUTS: readonly ShortcutItem<ShortcutId>[] = SHORTCUTS_DEF

function displayText(display: ShortcutDisplay): string {
  if ('textKey' in display) return t(display.textKey)
  return display.keys.join(display.join === 'plus' ? ' + ' : ' ')
}

/** 完整写法，如 “Ctrl + C”、“0 或 双击” */
export function formatShortcutText(item: ShortcutItem): string {
  const separator = item.separator === 'slash' ? ' / ' : ` ${t('shortcuts.or')} `
  return item.shortcuts.map(displayText).join(separator)
}

/** 快捷键条目的本地化名称 */
export function shortcutLabel(item: ShortcutItem): string {
  return t(`shortcuts.items.${item.id}.label`)
}

/** 快捷键条目的本地化说明（没有说明时返回 undefined） */
export function shortcutDesc(item: ShortcutItem): string | undefined {
  const key = `shortcuts.items.${item.id}.desc`
  return te(key) ? t(key) : undefined
}

/** 快捷键条目的本地化搜索别名 */
export function shortcutKeywords(item: ShortcutItem): string[] {
  return tList(`shortcuts.items.${item.id}.keywords`)
}

/** 自动生成搜索关键词：单个键名、组合写法与摘要 */
export function shortcutSearchKeywords(item: ShortcutItem): string[] {
  const words = new Set<string>()
  for (const display of item.shortcuts) {
    if ('textKey' in display) {
      words.add(t(display.textKey))
      continue
    }
    const compact = display.keys.join(display.join === 'plus' ? '+' : ' ')
    const spaced = display.keys.join(display.join === 'plus' ? ' + ' : ' ')
    for (const key of display.keys) words.add(key)
    words.add(compact)
    words.add(spaced)
  }
  words.add(formatShortcutText(item))
  return Array.from(words)
}
