<script setup lang="ts">
import type { SettingKey } from '../../types/settings'
import type { ShortcutId } from './shortcuts'

defineProps<{
  label: string
  desc?: string
  /** 对应的设置键：用于设置搜索跳转后定位并高亮该行 */
  settingKey?: SettingKey | ShortcutId | 'minSimilarity'
  /** 合并到同一行的额外设置键（例如精排开关与模式共用一行） */
  aliasSettingKey?: string
}>()
</script>

<template>
  <div class="settings-row" :data-setting-key="settingKey">
    <span
      v-if="aliasSettingKey"
      :data-setting-key="aliasSettingKey"
      class="setting-key-alias"
      aria-hidden="true"
    />
    <div class="settings-row-main">
      <div class="settings-label">{{ label }}</div>
      <div v-if="desc || $slots.desc" class="settings-desc">
        <slot name="desc">{{ desc }}</slot>
      </div>
    </div>
    <slot />
  </div>
</template>
