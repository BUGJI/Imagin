<script setup lang="ts">
import type { SettingKey } from '../../types/settings'
import type { ShortcutId } from './shortcuts'

defineProps<{
  label: string
  desc?: string
  /** 对应的设置键：用于设置搜索跳转后定位并高亮该行 */
  settingKey?: SettingKey | ShortcutId
}>()
</script>

<template>
  <div class="settings-row" :data-setting-key="settingKey">
    <div class="settings-row-main">
      <div class="settings-label">{{ label }}</div>
      <div v-if="desc || $slots.desc" class="settings-desc">
        <slot name="desc">{{ desc }}</slot>
      </div>
    </div>
    <slot />
  </div>
</template>
