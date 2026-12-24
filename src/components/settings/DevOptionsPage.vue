<script setup lang="ts">
import { computed } from 'vue'

import {
  devOptions,
  imageBufferLazy,
  imagePreload,
  imageTallCap,
  lightboxZoomMax,
  lightboxZoomMin,
  lightboxZoomStep,
  scanExcludeHidden,
  thumbFilter,
  thumbSkipMaxBytes,
} from '../../stores/preferences'
import type { SettingKey } from '../../types/settings'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'

const disabled = computed(() => !devOptions.value)

const resetKeys: SettingKey[] = [
  'lightboxZoomMin',
  'lightboxZoomMax',
  'lightboxZoomStep',
  'imageBufferLazy',
  'imagePreload',
  'imageTallCap',
  'thumbFilter',
  'thumbSkipMaxBytes',
  'scanExcludeHidden',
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
    <SettingPageHeader
      title="开发者选项"
      desc="面向开发者的调试与实验性可调策略，修改后自动保存。"
      :keys="resetKeys"
    />

    <SettingCard>
      <SettingRow label="启用开发者选项" desc="关闭时下方所有项目不可操作；已保存的策略仍会生效">
        <el-switch v-model="devOptions" aria-label="启用开发者选项" />
      </SettingRow>
    </SettingCard>

    <SettingCard title="灯箱缩放">
      <SettingRow label="最小缩放倍数" desc="灯箱图片可缩小到的下限（1 = 恰好适配窗口）">
        <el-input-number
          v-model="lightboxZoomMin"
          :min="0.1"
          :max="100"
          :step="0.1"
          :precision="1"
          :disabled="disabled"
          controls-position="right"
          class="num-input"
          aria-label="灯箱最小缩放倍数"
        />
      </SettingRow>
      <SettingRow label="最大缩放倍数" desc="灯箱图片可放大到的上限倍数；低于最小值时自动同步最小值">
        <el-input-number
          v-model="lightboxZoomMax"
          :min="0.1"
          :max="100"
          :step="1"
          :precision="1"
          :disabled="disabled"
          controls-position="right"
          class="num-input"
          aria-label="灯箱最大缩放倍数"
        />
      </SettingRow>
      <SettingRow label="每档缩放倍率" desc="滚轮、按钮与快捷键每次放大/缩小的倍率（如 1.2 = 每次放大 20%）">
        <el-input-number
          v-model="lightboxZoomStep"
          :min="1.01"
          :max="2"
          :step="0.05"
          :precision="2"
          :disabled="disabled"
          controls-position="right"
          class="num-input"
          aria-label="灯箱每档缩放倍率"
        />
      </SettingRow>
    </SettingCard>

    <SettingCard title="图片加载与预加载">
      <SettingRow
        label="缓冲区图片懒加载"
        desc="滚动态下视口外的缓冲卡片暂不请求图片，停止滚动后再加载；关闭 = 缓冲区立即加载"
      >
        <el-switch v-model="imageBufferLazy" :disabled="disabled" aria-label="缓冲区图片懒加载" />
      </SettingRow>
      <SettingRow label="预加载距离" desc="在视口上下各提前多远渲染卡片；越大越不容易出现空白，但同时加载更多">
        <div class="dev-slider">
          <el-slider
            v-model="imagePreload"
            :min="0"
            :max="3000"
            :step="100"
            :show-tooltip="false"
            :disabled="disabled"
            aria-label="预加载距离"
          />
          <span class="dev-slider-value">{{ imagePreload }} px</span>
        </div>
      </SettingRow>
      <SettingRow
        label="卡片比例限制"
        desc="开：瀑布流卡片宽高比限制在约 1:3.3 ~ 3:1，极端长图/宽图封顶显示；关：保持原比例显示"
      >
        <el-switch v-model="imageTallCap" :disabled="disabled" aria-label="卡片比例限制" />
      </SettingRow>
    </SettingCard>

    <SettingCard title="目录扫描">
      <SettingRow
        label="排除隐藏文件夹"
        desc="开：扫描时跳过以 . 开头的文件夹（如 .git、.obsidian）与带系统隐藏属性的文件夹；关：全部扫描。.imagin_cache 与系统目录始终排除，修改后需更新索引或重建缓存生效"
      >
        <el-switch v-model="scanExcludeHidden" :disabled="disabled" aria-label="排除隐藏文件夹" />
      </SettingRow>
    </SettingCard>

    <SettingCard title="图片压缩">
      <SettingRow label="缩放算法" desc="缩略图等比缩小使用的重采样算法：越快越省 CPU，越清晰编码越慢">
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
        desc="原图宽度不超过缩略图最大宽度且文件不超过该值时，不生成缩略图、直接显示原图（0 = 不跳过）"
      >
        <div class="dev-inline">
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
          <span class="unit">{{ skipText }}</span>
        </div>
      </SettingRow>
      <p class="field-hint dev-footnote">
        缩略图最大宽度 / WebP 编码质量 / 并发 worker 数在「缓存」页调整；压缩策略仅对之后新生成或重建的缩略图生效。
      </p>
    </SettingCard>
  </div>
</template>
