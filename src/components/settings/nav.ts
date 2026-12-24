import type { Component } from 'vue'
import { Image as ImageIcon, Info, Palette, Puzzle, Wrench } from 'lucide-vue-next'

import type { SettingsSection } from '../../types/settings'

export interface NavLeaf {
  key: SettingsSection
  label: string
}

export interface NavGroup {
  id: string
  label: string
  icon: Component
  children: NavLeaf[]
}

export interface NavItem {
  key: SettingsSection
  label: string
  icon: Component
}

export type NavNode = NavGroup | NavItem

/**
 * 设置导航分组：外观 / 浏览与缓存 / 扩展，开发者选项与关于作为一级入口。
 * 收藏与标签独立成页，便于后续在「扩展」分组下继续增加功能页。
 */
export const SETTINGS_NAV: NavNode[] = [
  {
    id: 'appearance',
    label: '外观',
    icon: Palette,
    children: [
      { key: 'theme', label: '主题' },
      { key: 'interface', label: '界面' },
    ],
  },
  {
    id: 'browse',
    label: '浏览与缓存',
    icon: ImageIcon,
    children: [
      { key: 'grid', label: '网格' },
      { key: 'card', label: '卡片' },
      { key: 'lightbox', label: '灯箱' },
      { key: 'cache', label: '缓存' },
    ],
  },
  {
    id: 'extensions',
    label: '扩展',
    icon: Puzzle,
    children: [
      { key: 'favorites', label: '收藏' },
      { key: 'tags', label: '标签' },
    ],
  },
  { key: 'dev-options', label: '开发者选项', icon: Wrench },
  { key: 'about', label: '关于', icon: Info },
]

export function isNavGroup(node: NavNode): node is NavGroup {
  return 'children' in node
}
