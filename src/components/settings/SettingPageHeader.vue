<script setup lang="ts">
import type { SettingKey } from '../../types/settings'
import ResetDefaultsButton from './ResetDefaultsButton.vue'

defineProps<{
  title: string
  keys: readonly SettingKey[]
}>()
</script>

<template>
  <header class="settings-page-head">
    <div>
      <h2>{{ title }}</h2>
    </div>
    <div class="settings-page-head-actions">
      <slot />
      <ResetDefaultsButton :keys="keys" />
    </div>
  </header>
</template>
