import type { Component } from 'vue'
import { Image as ImageIcon, Info, Palette, Puzzle, Wrench } from 'lucide-vue-next'

import type { SettingsSection } from '../../types/settings'
import { SETTINGS_GROUPS, SETTINGS_PAGES } from './catalog'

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
 * 分组只是静态标题（不可折叠），页面名称统一取自 catalog，供搜索索引共用。
 */
export const SETTINGS_NAV: NavNode[] = [
  {
    id: 'appearance',
    label: SETTINGS_GROUPS.appearance,
    icon: Palette,
    children: [
      { key: 'theme', label: SETTINGS_PAGES.theme.label },
      { key: 'interface', label: SETTINGS_PAGES.interface.label },
      { key: 'folders', label: SETTINGS_PAGES.folders.label },
      { key: 'grid', label: SETTINGS_PAGES.grid.label },
      { key: 'card', label: SETTINGS_PAGES.card.label },
    ],
  },
  {
    id: 'browse',
    label: SETTINGS_GROUPS.browse,
    icon: ImageIcon,
    children: [
      { key: 'lightbox', label: SETTINGS_PAGES.lightbox.label },
      { key: 'shortcuts', label: SETTINGS_PAGES.shortcuts.label },
      { key: 'cache', label: SETTINGS_PAGES.cache.label },
    ],
  },
  {
    id: 'extensions',
    label: SETTINGS_GROUPS.extensions,
    icon: Puzzle,
    children: [
      { key: 'favorites', label: SETTINGS_PAGES.favorites.label },
      { key: 'tags', label: SETTINGS_PAGES.tags.label },
    ],
  },
  { key: 'dev-options', label: SETTINGS_PAGES['dev-options'].label, icon: Wrench },
  { key: 'about', label: SETTINGS_PAGES.about.label, icon: Info },
]

export function isNavGroup(node: NavNode): node is NavGroup {
  return 'children' in node
}
