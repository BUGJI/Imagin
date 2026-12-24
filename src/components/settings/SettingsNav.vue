<script setup lang="ts">
import type { SettingsSection } from '../../types/settings'
import { isNavGroup as isGroup, SETTINGS_NAV as navTree } from './nav'

const props = defineProps<{
  modelValue: SettingsSection
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', value: SettingsSection): void
}>()

function select(key: SettingsSection): void {
  emit('update:modelValue', key)
}
</script>

<template>
  <nav class="settings-nav" aria-label="设置分类">
    <template v-for="node in navTree" :key="isGroup(node) ? node.id : node.key">
      <template v-if="isGroup(node)">
        <div class="settings-nav-group">
          <component :is="node.icon" :size="13" />
          <span class="settings-nav-label">{{ node.label }}</span>
        </div>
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
