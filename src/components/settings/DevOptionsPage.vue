<script setup lang="ts">
import { computed, watch } from 'vue'

import { t } from '../../i18n'
import {
  DEV_OPTION_KEYS,
  devOptions,
  embeddingMemoryMiB,
  embeddingQueryCacheSize,
  embeddingVerificationTools,
  imageBufferLazy,
  imagePreload,
  rerankTopK,
  semanticTopK,
  thumbFilter,
  thumbSkipMaxBytes,
} from '../../stores/preferences'
import type { SettingKey } from '../../types/settings'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
import SettingSlider from './SettingSlider.vue'

const disabled = computed(() => !devOptions.value)

// 打开开发者选项时默认启用质量验证工具；之后用户可单独关闭，关闭开发者选项会恢复默认关闭
watch(devOptions, (enabled) => {
  if (enabled) embeddingVerificationTools.value = true
})

const resetKeys: SettingKey[] = [...DEV_OPTION_KEYS]

const FILTER_OPTIONS = [
  { value: 'triangle', labelKey: 'settings.dev.filterTriangle' },
  { value: 'catmullrom', labelKey: 'settings.dev.filterCatmullrom' },
  { value: 'lanczos3', labelKey: 'settings.dev.filterLanczos3' },
] as const

const skipText = computed(() =>
  thumbSkipMaxBytes.value === 0
    ? t('settings.dev.skipZero')
    : `${Math.round(thumbSkipMaxBytes.value / 1024)} KB`,
)
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader :title="t('settings.pages.dev-options')" :keys="resetKeys" />

    <SettingCard>
      <SettingRow
        :label="t('settings.dev.enabled')"
        :desc="t('settings.dev.enabledDesc')"
        setting-key="devOptions"
      >
        <el-switch v-model="devOptions" :aria-label="t('settings.dev.enabled')" />
      </SettingRow>
    </SettingCard>

    <SettingCard
      :title="t('settings.dev.loadCard')"
      class="dev-card"
      :class="{ 'is-disabled': disabled }"
    >
      <SettingRow :label="t('settings.dev.lazy')" setting-key="imageBufferLazy">
        <el-switch
          v-model="imageBufferLazy"
          :disabled="disabled"
          :aria-label="t('settings.dev.lazy')"
        />
      </SettingRow>
      <SettingRow :label="t('settings.dev.preload')" setting-key="imagePreload">
        <SettingSlider
          v-model="imagePreload"
          :min="0"
          :max="3000"
          :step="100"
          :precision="0"
          suffix="px"
          :disabled="disabled"
          :aria-label="t('settings.dev.preload')"
        />
      </SettingRow>
    </SettingCard>

    <SettingCard
      :title="t('settings.dev.compressCard')"
      class="dev-card"
      :class="{ 'is-disabled': disabled }"
    >
      <SettingRow :label="t('settings.dev.filter')" setting-key="thumbFilter">
        <el-select
          v-model="thumbFilter"
          :disabled="disabled"
          class="dev-select"
          :aria-label="t('settings.dev.filterAria')"
        >
          <el-option
            v-for="item in FILTER_OPTIONS"
            :key="item.value"
            :label="t(item.labelKey)"
            :value="item.value"
          />
        </el-select>
      </SettingRow>
      <SettingRow
        :label="t('settings.dev.skip')"
        :desc="t('settings.dev.skipDesc')"
        setting-key="thumbSkipMaxBytes"
      >
        <div class="setting-inline">
          <el-input-number
            v-model="thumbSkipMaxBytes"
            :min="0"
            :max="16777216"
            :step="65536"
            :precision="0"
            :disabled="disabled"
            controls-position="right"
            class="num-input dev-number"
            :aria-label="t('settings.dev.skip')"
          />
          <span class="setting-inline-note">{{ skipText }}</span>
        </div>
      </SettingRow>
    </SettingCard>

    <SettingCard
      :title="t('settings.dev.embeddingCard')"
      class="dev-card"
      :class="{ 'is-disabled': disabled }"
    >
      <SettingRow
        :label="t('settings.dev.embeddingVerificationTools')"
        :desc="t('settings.dev.embeddingVerificationToolsDesc')"
        setting-key="embeddingVerificationTools"
      >
        <el-switch
          v-model="embeddingVerificationTools"
          :disabled="disabled"
          :aria-label="t('settings.dev.embeddingVerificationTools')"
        />
      </SettingRow>
      <SettingRow
        :label="t('settings.dev.embeddingQueryCacheSize')"
        :desc="t('settings.dev.embeddingQueryCacheSizeDesc')"
        setting-key="embeddingQueryCacheSize"
      >
        <el-input-number
          v-model="embeddingQueryCacheSize"
          :min="0"
          :max="512"
          :precision="0"
          :disabled="disabled"
          controls-position="right"
          class="num-input dev-number"
          :aria-label="t('settings.dev.embeddingQueryCacheSize')"
        />
      </SettingRow>
      <SettingRow
        :label="t('settings.dev.semanticTopK')"
        :desc="t('settings.dev.semanticTopKDesc')"
        setting-key="semanticTopK"
      >
        <el-input-number
          v-model="semanticTopK"
          :min="10"
          :max="200"
          :precision="0"
          :disabled="disabled"
          controls-position="right"
          class="num-input dev-number"
          :aria-label="t('settings.dev.semanticTopK')"
        />
      </SettingRow>
      <SettingRow
        :label="t('settings.dev.rerankTopK')"
        :desc="t('settings.dev.rerankTopKDesc')"
        setting-key="rerankTopK"
      >
        <el-input-number
          v-model="rerankTopK"
          :min="5"
          :max="50"
          :precision="0"
          :disabled="disabled"
          controls-position="right"
          class="num-input dev-number"
          :aria-label="t('settings.dev.rerankTopK')"
        />
      </SettingRow>
      <SettingRow
        :label="t('settings.dev.embeddingMemory')"
        :desc="t('settings.dev.embeddingMemoryDesc')"
        setting-key="embeddingMemoryMiB"
      >
        <SettingSlider
          v-model="embeddingMemoryMiB"
          :min="64"
          :max="4096"
          :step="64"
          :precision="0"
          suffix="MiB"
          :disabled="disabled"
          :aria-label="t('settings.dev.embeddingMemory')"
        />
      </SettingRow>
    </SettingCard>
  </div>
</template>
