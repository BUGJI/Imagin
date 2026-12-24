<script setup lang="ts">
import { ref, type Component } from 'vue'
import {
  ChevronDown,
  Image as ImageIcon,
  Info,
  Palette,
  Star,
  Wrench,
} from 'lucide-vue-next'

import type { SettingsSection } from '../../types/settings'

interface NavLeaf {
  key: SettingsSection
  label: string
}

interface NavGroup {
  id: string
  label: string
  icon: Component
  children: NavLeaf[]
}

interface NavItem {
  key: SettingsSection
  label: string
  icon: Component
}

type NavNode = NavGroup | NavItem

const props = defineProps<{
  modelValue: SettingsSection
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', value: SettingsSection): void
}>()

// 分组参照 image_browser：外观 / 浏览 / 扩展 / 关于，只列出 Imagin 已实现的功能页
const navTree: NavNode[] = [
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
    label: '浏览',
    icon: ImageIcon,
    children: [
      { key: 'card', label: '网格与卡片' },
      { key: 'cache', label: '缓存' },
    ],
  },
  {
    id: 'extensions',
    label: '扩展',
    icon: Star,
    children: [{ key: 'tags', label: '收藏与标签' }],
  },
  { key: 'dev-options', label: '开发者选项', icon: Wrench },
  { key: 'about', label: '关于', icon: Info },
]

const expanded = ref<Record<string, boolean>>({
  appearance: true,
  browse: true,
  extensions: true,
})

function isGroup(node: NavNode): node is NavGroup {
  return 'children' in node
}

function isExpanded(id: string): boolean {
  return expanded.value[id] !== false
}

function toggle(id: string): void {
  expanded.value[id] = !isExpanded(id)
}

function select(key: SettingsSection): void {
  emit('update:modelValue', key)
}
</script>

<template>
  <nav class="settings-nav" aria-label="设置分类">
    <template v-for="node in navTree" :key="isGroup(node) ? node.id : node.key">
      <template v-if="isGroup(node)">
        <button
          type="button"
          class="settings-nav-item settings-nav-group"
          :aria-expanded="isExpanded(node.id)"
          @click="toggle(node.id)"
        >
          <component :is="node.icon" :size="15" />
          <span class="settings-nav-label">{{ node.label }}</span>
          <ChevronDown
            :size="13"
            class="settings-nav-chevron"
            :class="{ open: isExpanded(node.id) }"
          />
        </button>
        <div v-show="isExpanded(node.id)" class="settings-nav-children">
          <button
            v-for="child in node.children"
            :key="child.key"
            type="button"
            class="settings-nav-item settings-nav-leaf"
            :class="{ active: props.modelValue === child.key }"
            :aria-current="props.modelValue === child.key ? 'page' : undefined"
            @click="select(child.key)"
          >
            {{ child.label }}
          </button>
        </div>
      </template>
      <button
        v-else
        type="button"
        class="settings-nav-item"
        :class="{ active: props.modelValue === node.key }"
        :aria-current="props.modelValue === node.key ? 'page' : undefined"
        @click="select(node.key)"
      >
        <component :is="node.icon" :size="15" />
        <span class="settings-nav-label">{{ node.label }}</span>
      </button>
    </template>
  </nav>
</template>
