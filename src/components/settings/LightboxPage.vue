<script setup lang="ts">
import {
  lightboxZoomMax,
  lightboxZoomMin,
  lightboxZoomStep,
  wheelAction,
} from '../../stores/preferences'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      title="灯箱"
      :keys="['lightboxWheelAction', 'lightboxZoomMin', 'lightboxZoomMax', 'lightboxZoomStep']"
    />

    <SettingCard title="灯箱交互">
      <SettingRow label="滚轮行为" setting-key="lightboxWheelAction">
        <el-radio-group v-model="wheelAction" aria-label="灯箱滚轮行为">
          <el-radio-button value="zoom">缩放图片</el-radio-button>
          <el-radio-button value="navigate">切换图片</el-radio-button>
        </el-radio-group>
      </SettingRow>
    </SettingCard>

    <SettingCard title="灯箱缩放">
      <SettingRow label="最小缩放倍数" desc="1 = 恰好适配窗口" setting-key="lightboxZoomMin">
        <el-input-number
          v-model="lightboxZoomMin"
          :min="0.1"
          :max="100"
          :step="0.1"
          :precision="1"
          controls-position="right"
          class="num-input"
          aria-label="灯箱最小缩放倍数"
        />
      </SettingRow>
      <SettingRow label="最大缩放倍数" setting-key="lightboxZoomMax">
        <el-input-number
          v-model="lightboxZoomMax"
          :min="0.1"
          :max="100"
          :step="1"
          :precision="1"
          controls-position="right"
          class="num-input"
          aria-label="灯箱最大缩放倍数"
        />
      </SettingRow>
      <SettingRow label="每档缩放倍率" desc="如 1.2 = 每次放大 20%" setting-key="lightboxZoomStep">
        <el-input-number
          v-model="lightboxZoomStep"
          :min="1.01"
          :max="2"
          :step="0.05"
          :precision="2"
          controls-position="right"
          class="num-input"
          aria-label="灯箱每档缩放倍率"
        />
      </SettingRow>
    </SettingCard>
  </div>
</template>
