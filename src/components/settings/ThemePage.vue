<script setup lang="ts">
import { Check } from 'lucide-vue-next'

import {
  ACCENT_PRESETS,
  accentColor,
  accentDisplayName,
  currentAccentHex,
  isDark,
  resetAccentColor,
  setAccentColor,
  theme,
} from '../../stores/theme'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'

const presetColors = ACCENT_PRESETS.map((preset) => preset.light)

function onPickerChange(value: string | null): void {
  if (!value) {
    resetAccentColor()
    return
  }
  const hex = value.slice(0, 7)
  if (hex.startsWith('#')) setAccentColor(hex)
}
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader title="主题" :keys="['theme', 'accentColor']" />

    <SettingCard title="主题模式">
      <SettingRow label="界面明暗">
        <el-radio-group v-model="theme" aria-label="主题模式">
          <el-radio-button value="light">亮色</el-radio-button>
          <el-radio-button value="dark">暗色</el-radio-button>
          <el-radio-button value="black">纯黑</el-radio-button>
        </el-radio-group>
      </SettingRow>
    </SettingCard>

    <SettingCard title="强调色">
      <SettingRow label="界面强调色">
        <template #desc>当前：{{ accentDisplayName }}</template>
        <div class="accent-picker">
          <div class="accent-swatches" role="radiogroup" aria-label="预设强调色">
            <button
              v-for="preset in ACCENT_PRESETS"
              :key="preset.id"
              type="button"
              role="radio"
              class="accent-swatch"
              :class="{ active: accentColor === preset.id }"
              :style="{
                '--swatch': isDark ? preset.dark : preset.light,
                '--swatch-ink': isDark ? preset.darkInk : preset.lightInk,
              }"
              :title="preset.label"
              :aria-label="preset.label"
              :aria-checked="accentColor === preset.id"
              @click="setAccentColor(preset.id)"
            >
              <Check v-if="accentColor === preset.id" :size="14" />
            </button>
          </div>
          <el-tooltip content="自定义强调色" placement="top" :show-after="300">
            <span class="accent-custom">
              <el-color-picker
                :model-value="currentAccentHex"
                :predefine="presetColors"
                @change="onPickerChange"
              />
            </span>
          </el-tooltip>
        </div>
      </SettingRow>
    </SettingCard>
  </div>
</template>
