<script setup lang="ts">
import { computed, watch } from 'vue'
import { Check } from 'lucide-vue-next'

import { t } from '../../i18n'
import {
  ACCENT_PRESETS,
  accentColor,
  accentDisplayName,
  accentPresetLabel,
  currentAccentHex,
  darkDefaultBlack,
  isDark,
  resetAccentColor,
  setAccentColor,
  setTheme,
  theme,
} from '../../stores/theme'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'

const presetColors = ACCENT_PRESETS.map((preset) => preset.light)

/** 设置页只展示亮色 / 暗色；纯黑由“暗色默认使用纯黑”开关决定 */
const themeChoice = computed({
  get: () => (theme.value === 'light' ? 'light' : 'dark'),
  set: (value: string) => {
    if (value === 'light') setTheme('light')
    else setTheme(darkDefaultBlack.value ? 'black' : 'dark')
  },
})

/** 切换开关时同步当前暗色外观，便于直接预览纯黑 / 常规暗色 */
watch(darkDefaultBlack, (enabled) => {
  if (theme.value === 'light') return
  setTheme(enabled ? 'black' : 'dark')
})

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
    <SettingPageHeader
      :title="t('settings.pages.theme')"
      :keys="['theme', 'darkDefaultBlack', 'accentColor']"
    />

    <SettingCard :title="t('settings.theme.modeCard')">
      <SettingRow :label="t('settings.theme.appearance')" setting-key="theme">
        <el-radio-group v-model="themeChoice" :aria-label="t('settings.theme.modeCard')">
          <el-radio-button value="light">{{ t('settings.theme.light') }}</el-radio-button>
          <el-radio-button value="dark">{{ t('settings.theme.dark') }}</el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow
        :label="t('settings.theme.darkDefaultBlack')"
        :desc="t('settings.theme.darkDefaultBlackDesc')"
        setting-key="darkDefaultBlack"
      >
        <el-switch
          v-model="darkDefaultBlack"
          :aria-label="t('settings.theme.darkDefaultBlack')"
        />
      </SettingRow>
    </SettingCard>

    <SettingCard :title="t('settings.theme.accentCard')">
      <SettingRow :label="t('settings.theme.accentLabel')" setting-key="accentColor">
        <template #desc>
          {{ t('settings.theme.accentDesc', { name: accentDisplayName }) }}
        </template>
        <div class="accent-picker">
          <div
            class="accent-swatches"
            role="radiogroup"
            :aria-label="t('settings.theme.presetsAria')"
          >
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
              :title="accentPresetLabel(preset.id)"
              :aria-label="accentPresetLabel(preset.id)"
              :aria-checked="accentColor === preset.id"
              @click="setAccentColor(preset.id)"
            >
              <Check v-if="accentColor === preset.id" :size="14" />
            </button>
          </div>
          <el-tooltip :content="t('settings.theme.customTooltip')" placement="top" :show-after="300">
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
