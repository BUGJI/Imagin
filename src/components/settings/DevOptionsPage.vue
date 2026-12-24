<script setup lang="ts">
import { computed } from 'vue'

import {
  devOptions,
  imageBufferLazy,
  imagePreload,
  imageTallCap,
  thumbFilter,
  thumbSkipMaxBytes,
} from '../../stores/preferences'
import type { SettingKey } from '../../types/settings'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
import SettingSlider from './SettingSlider.vue'

const disabled = computed(() => !devOptions.value)

const resetKeys: SettingKey[] = [
  'imageBufferLazy',
  'imagePreload',
  'imageTallCap',
  'thumbFilter',
  'thumbSkipMaxBytes',
]

const FILTER_OPTIONS = [
  { value: 'triangle', label: '三角（最快）' },
  { value: 'catmullrom', label: 'Catmull-Rom（均衡）' },
  { value: 'lanczos3', label: 'Lanczos3（最清晰）' },
] as const

const skipText = computed(() =>
  thumbSkipMaxBytes.value === 0
    ? '0 = 不跳过'
    : `${Math.round(thumbSkipMaxBytes.value / 1024)} KB`,
)
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader title="开发者选项" :keys="resetKeys" />

    <SettingCard>
      <SettingRow label="启用开发者选项" setting-key="devOptions">
        <el-switch v-model="devOptions" aria-label="启用开发者选项" />
      </SettingRow>
    </SettingCard>

    <SettingCard
      title="图片加载与预加载"
      class="dev-card"
      :class="{ 'is-disabled': disabled }"
    >
      <SettingRow label="缓冲区图片懒加载" setting-key="imageBufferLazy">
        <el-switch v-model="imageBufferLazy" :disabled="disabled" aria-label="缓冲区图片懒加载" />
      </SettingRow>
      <SettingRow label="预加载距离" setting-key="imagePreload">
        <SettingSlider
          v-model="imagePreload"
          :min="0"
          :max="3000"
          :step="100"
          :precision="0"
          suffix="px"
          :disabled="disabled"
          aria-label="预加载距离"
        />
      </SettingRow>
      <SettingRow label="卡片比例限制" desc="限制极端长宽比" setting-key="imageTallCap">
        <el-switch v-model="imageTallCap" :disabled="disabled" aria-label="卡片比例限制" />
      </SettingRow>
    </SettingCard>

    <SettingCard title="图片压缩" class="dev-card" :class="{ 'is-disabled': disabled }">
      <SettingRow label="缩放算法" setting-key="thumbFilter">
        <el-select
          v-model="thumbFilter"
          :disabled="disabled"
          class="dev-select"
          aria-label="缩略图缩放算法"
        >
          <el-option
            v-for="item in FILTER_OPTIONS"
            :key="item.value"
            :label="item.label"
            :value="item.value"
          />
        </el-select>
      </SettingRow>
      <SettingRow
        label="小图跳过压缩上限"
        desc="不超过缩略图宽度且文件小于该值时直接显示原图（0 = 不跳过）"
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
            aria-label="小图跳过压缩上限"
          />
          <span class="setting-inline-note">{{ skipText }}</span>
        </div>
      </SettingRow>
    </SettingCard>
  </div>
</template>
