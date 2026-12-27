/** 快捷键组合：join = 'plus' 时键帽间显示 +，默认紧挨显示（如 ← →） */
export interface ShortcutCombo {
  keys: readonly string[]
  join?: 'plain' | 'plus'
}

/** 非键盘操作，如“双击” */
export interface ShortcutText {
  text: string
}

export type ShortcutDisplay = ShortcutCombo | ShortcutText

export type ShortcutGroupId = 'lightbox' | 'gallery'

export interface ShortcutGroup {
  id: ShortcutGroupId
  title: string
}

export const SHORTCUT_GROUPS: readonly ShortcutGroup[] = [
  { id: 'lightbox', title: '灯箱' },
  { id: 'gallery', title: '图库与卡片' },
]

export interface ShortcutItem<Id extends string = string> {
  id: Id
  group: ShortcutGroupId
  label: string
  desc?: string
  /** 多个备选写法之间的分隔符：'or' 显示“或”，'slash' 显示“/” */
  separator?: 'or' | 'slash'
  shortcuts: readonly ShortcutDisplay[]
  /** 设置搜索额外别名（键名与组合写法会自动收录） */
  keywords?: readonly string[]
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
    label: '切换上一张 / 下一张',
    shortcuts: [{ keys: ['←', '→'] }],
    keywords: ['方向键', '上一张', '下一张', '切换图片', '左右', '翻页', '导航'],
  },
  {
    id: 'shortcut-lightbox-close',
    group: 'lightbox',
    label: '关闭灯箱',
    shortcuts: [{ keys: ['Esc'] }],
    keywords: ['退出', '返回', '关闭', '取消'],
  },
  {
    id: 'shortcut-lightbox-zoom-in',
    group: 'lightbox',
    label: '放大',
    shortcuts: [{ keys: ['+', '='] }],
    keywords: ['缩放', '放大', '变大', 'zoom'],
  },
  {
    id: 'shortcut-lightbox-zoom-out',
    group: 'lightbox',
    label: '缩小',
    shortcuts: [{ keys: ['-'] }],
    keywords: ['缩放', '缩小', '变小', 'zoom'],
  },
  {
    id: 'shortcut-lightbox-reset',
    group: 'lightbox',
    label: '重置缩放（适配窗口）',
    shortcuts: [{ keys: ['0'] }, { text: '双击' }],
    keywords: ['缩放', '重置', '适配', '还原', '原始大小', '双击'],
  },
  {
    id: 'shortcut-lightbox-info',
    group: 'lightbox',
    label: '显示 / 隐藏图片信息',
    shortcuts: [{ keys: ['I'] }],
    keywords: ['信息', '详情', '元数据', '参数', 'EXIF', 'info'],
  },
  {
    id: 'shortcut-lightbox-favorite',
    group: 'lightbox',
    label: '收藏 / 取消收藏',
    desc: '启用收藏功能时可用',
    shortcuts: [{ keys: ['S'] }],
    keywords: ['收藏', '星标', '喜欢', '取消收藏', 'favorite'],
  },
  {
    id: 'shortcut-lightbox-copy',
    group: 'lightbox',
    label: '复制当前图片（Ctrl+C）',
    desc: '复制原文件还是图片内容由上方“灯箱 Ctrl+C”决定',
    shortcuts: [{ keys: ['Ctrl', 'C'], join: 'plus' }],
    keywords: ['复制', '剪贴板', '粘贴', '原文件', '位图', '图片'],
  },
  {
    id: 'shortcut-lightbox-copy-path',
    group: 'lightbox',
    label: '复制完整路径',
    shortcuts: [{ keys: ['Ctrl', 'Shift', 'C'], join: 'plus' }],
    keywords: ['复制', '路径', '完整路径', '地址', '文件路径'],
  },

  // ---------- 图库与卡片 ----------
  {
    id: 'shortcut-gallery-move',
    group: 'gallery',
    label: '在卡片间移动焦点',
    shortcuts: [{ keys: ['←', '↑', '↓', '→'] }],
    keywords: ['方向键', '移动', '导航', '切换', '焦点', '选择', '卡片'],
  },
  {
    id: 'shortcut-gallery-home-end',
    group: 'gallery',
    label: '跳到首张 / 末张',
    shortcuts: [{ keys: ['Home', 'End'] }],
    keywords: ['首张', '末张', '第一张', '最后一张', '开头', '结尾', '跳转'],
  },
  {
    id: 'shortcut-gallery-page',
    group: 'gallery',
    label: '向上 / 向下翻页',
    shortcuts: [{ keys: ['PageUp', 'PageDown'] }],
    keywords: ['翻页', '上一页', '下一页', '向上', '向下', '滚动'],
  },
  {
    id: 'shortcut-gallery-open',
    group: 'gallery',
    label: '打开卡片',
    shortcuts: [{ keys: ['Enter'] }, { keys: ['Space'] }],
    keywords: ['打开', '预览', '灯箱', '大图', '空格', '确认'],
  },
  {
    id: 'shortcut-gallery-favorite',
    group: 'gallery',
    label: '收藏 / 取消收藏',
    desc: '启用收藏功能且卡片上显示收藏按钮时可用',
    shortcuts: [{ keys: ['S'] }],
    keywords: ['收藏', '星标', '喜欢', '取消收藏', 'favorite'],
  },
  {
    id: 'shortcut-gallery-copy',
    group: 'gallery',
    label: '复制原文件',
    desc: '卡片聚焦时可用，始终复制原文件',
    shortcuts: [{ keys: ['Ctrl', 'C'], join: 'plus' }],
    keywords: ['复制', '原文件', '剪贴板', '文件', '粘贴'],
  },
  {
    id: 'shortcut-gallery-copy-path',
    group: 'gallery',
    label: '复制完整路径',
    desc: '卡片聚焦时可用',
    shortcuts: [{ keys: ['Ctrl', 'Shift', 'C'], join: 'plus' }],
    keywords: ['复制', '路径', '完整路径', '地址', '文件路径'],
  },
  {
    id: 'shortcut-gallery-focus-search',
    group: 'gallery',
    label: '聚焦搜索框',
    shortcuts: [{ keys: ['Ctrl', 'F'], join: 'plus' }],
    keywords: ['搜索', '查找', '搜索框', '定位'],
  },
  {
    id: 'shortcut-gallery-search',
    group: 'gallery',
    label: '执行搜索 / 清空搜索',
    desc: '搜索框有内容时 Esc 清空，空时退出输入框',
    separator: 'slash',
    shortcuts: [{ keys: ['Enter'] }, { keys: ['Esc'] }],
    keywords: ['搜索', '清空', '退出', '确认', '取消', '搜索框'],
  },
] as const satisfies readonly ShortcutItem[]

export type ShortcutId = (typeof SHORTCUTS_DEF)[number]['id']

export const SHORTCUTS: readonly ShortcutItem<ShortcutId>[] = SHORTCUTS_DEF

function displayText(display: ShortcutDisplay): string {
  if ('text' in display) return display.text
  return display.keys.join(display.join === 'plus' ? ' + ' : ' ')
}

/** 完整写法，如 “Ctrl + C”、“0 或 双击” */
export function formatShortcutText(item: ShortcutItem): string {
  const separator = item.separator === 'slash' ? ' / ' : ' 或 '
  return item.shortcuts.map(displayText).join(separator)
}

/** 自动生成搜索关键词：单个键名、组合写法（Ctrl+C / Ctrl + C）与摘要 */
export function shortcutSearchKeywords(item: ShortcutItem): string[] {
  const words = new Set<string>()
  for (const display of item.shortcuts) {
    if ('text' in display) {
      words.add(display.text)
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
