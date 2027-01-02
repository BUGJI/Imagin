import type { Component } from 'vue'
import {
  FolderOpen, GalleryVerticalEnd, HardDrive, Image as ImageIcon, Info, Keyboard,
  LayoutGrid, Monitor, Palette, ScanText, Sparkles, Star, Tags, Wrench,
} from 'lucide-vue-next'

import type { SettingsSection } from '../../types/settings'
import {
  SETTINGS_GROUP_IDS,
  SETTINGS_PAGES,
  settingsGroupLabel,
  settingsPageLabel,
  type SettingsGroupId,
} from './catalog'

const icons: Record<SettingsSection, Component> = {
  theme: Palette,
  interface: Monitor,
  grid: LayoutGrid,
  card: GalleryVerticalEnd,
  lightbox: ImageIcon,
  shortcuts: Keyboard,
  folders: FolderOpen,
  favorites: Star,
  tags: Tags,
  cache: HardDrive,
  ocr: ScanText,
  embedding: Sparkles,
  'dev-options': Wrench,
  about: Info,
}

const sections = Object.keys(SETTINGS_PAGES) as SettingsSection[]

function itemsFor(group: SettingsGroupId | null) {
  return sections
    .filter((key) => SETTINGS_PAGES[key].group === group)
    .map((key) => ({ key, label: settingsPageLabel(key), icon: icons[key] }))
}

export function createSettingsNav() {
  return [
    ...SETTINGS_GROUP_IDS.map((id) => ({
      id,
      label: settingsGroupLabel(id),
      children: itemsFor(id),
    })),
    { id: 'other', label: '', children: itemsFor(null) },
  ]
}
