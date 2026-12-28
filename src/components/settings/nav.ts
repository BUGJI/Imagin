import type { Component } from 'vue'
import { Image as ImageIcon, Info, Palette, Puzzle, Wrench } from 'lucide-vue-next'

import type { SettingsSection } from '../../types/settings'
import { settingsGroupLabel, settingsPageLabel } from './catalog'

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
export function createSettingsNav(): NavNode[] {
  return [
    {
      id: 'appearance',
      label: settingsGroupLabel('appearance'),
      icon: Palette,
      children: [
        { key: 'theme', label: settingsPageLabel('theme') },
        { key: 'interface', label: settingsPageLabel('interface') },
        { key: 'folders', label: settingsPageLabel('folders') },
        { key: 'grid', label: settingsPageLabel('grid') },
        { key: 'card', label: settingsPageLabel('card') },
      ],
    },
    {
      id: 'browse',
      label: settingsGroupLabel('browse'),
      icon: ImageIcon,
      children: [
        { key: 'lightbox', label: settingsPageLabel('lightbox') },
        { key: 'shortcuts', label: settingsPageLabel('shortcuts') },
        { key: 'cache', label: settingsPageLabel('cache') },
      ],
    },
    {
      id: 'extensions',
      label: settingsGroupLabel('extensions'),
      icon: Puzzle,
      children: [
        { key: 'favorites', label: settingsPageLabel('favorites') },
        { key: 'tags', label: settingsPageLabel('tags') },
      ],
    },
    { key: 'dev-options', label: settingsPageLabel('dev-options'), icon: Wrench },
    { key: 'about', label: settingsPageLabel('about'), icon: Info },
  ]
}

export function isNavGroup(node: NavNode): node is NavGroup {
  return 'children' in node
}
