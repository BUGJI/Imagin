<script setup lang="ts">
import { computed } from 'vue'

import { t } from '../../i18n'
import type { SettingsSection } from '../../types/settings'
import { createSettingsNav } from './nav'

const props = defineProps<{
  modelValue: SettingsSection
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', value: SettingsSection): void
}>()

const navTree = computed(() => createSettingsNav())
</script>

<template>
  <nav class="settings-nav" :aria-label="t('settings.navAria')">
    <div v-for="group in navTree" :key="group.id" class="settings-nav-section">
      <div v-if="group.label" class="settings-nav-group">{{ group.label }}</div>
      <button
        v-for="child in group.children"
        :key="child.key"
        type="button"
        class="settings-nav-item"
        :class="{ active: props.modelValue === child.key }"
        :aria-current="props.modelValue === child.key ? 'page' : undefined"
        @click="emit('update:modelValue', child.key)"
      >
        <component :is="child.icon" :size="16" aria-hidden="true" />
        <span class="settings-nav-label">{{ child.label }}</span>
      </button>
    </div>
  </nav>
</template>
