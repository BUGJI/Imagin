<script setup lang="ts">
import { computed } from 'vue'

import { t } from '../../i18n'
import type { SettingsSection } from '../../types/settings'
import { createSettingsNav, isNavGroup as isGroup } from './nav'

const props = defineProps<{
  modelValue: SettingsSection
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', value: SettingsSection): void
}>()

const navTree = computed(() => createSettingsNav())

function select(key: SettingsSection): void {
  emit('update:modelValue', key)
}
</script>

<template>
  <nav class="settings-nav" :aria-label="t('settings.navAria')">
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
