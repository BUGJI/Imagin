<script setup lang="ts">
import { ref, watch } from 'vue'
import { ChevronDown } from 'lucide-vue-next'

import type { SettingsSection } from '../../types/settings'
import { isNavGroup as isGroup, SETTINGS_NAV as navTree } from './nav'

const props = defineProps<{
  modelValue: SettingsSection
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', value: SettingsSection): void
}>()

const expanded = ref<Record<string, boolean>>({
  appearance: true,
  browse: true,
  extensions: true,
})

// 当前页位于折叠分组内时自动展开，避免选中项被隐藏
watch(
  () => props.modelValue,
  (value) => {
    for (const node of navTree) {
      if (isGroup(node) && node.children.some((child) => child.key === value)) {
        expanded.value[node.id] = true
      }
    }
  },
  { immediate: true },
)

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
          :aria-controls="`settings-nav-group-${node.id}`"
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
        <div
          :id="`settings-nav-group-${node.id}`"
          class="settings-nav-children"
          :class="{ collapsed: !isExpanded(node.id) }"
        >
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
