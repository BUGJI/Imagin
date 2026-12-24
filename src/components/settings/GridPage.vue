<script setup lang="ts">
import {
  COLUMN_BASE_WIDTH,
  ZOOM_MAX_MAX,
  ZOOM_MAX_MIN,
  ZOOM_MIN,
  itemZoom,
  rememberZoom,
  viewMode,
  zoomMax,
} from '../../stores/preferences'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
import SettingSlider from './SettingSlider.vue'
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      title="网格"
      :keys="['viewMode', 'itemZoom', 'zoomMax', 'rememberZoom']"
    />

    <SettingCard title="浏览与缩放">
      <SettingRow label="浏览模式" setting-key="viewMode">
        <el-radio-group v-model="viewMode" aria-label="浏览模式">
          <el-radio-button value="masonry">瀑布流</el-radio-button>
          <el-radio-button value="grid">网格</el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow label="卡片缩放" setting-key="itemZoom">
        <template #desc>列宽约 {{ Math.round(COLUMN_BASE_WIDTH / itemZoom) }} px</template>
        <SettingSlider
          v-model="itemZoom"
          :min="ZOOM_MIN"
          :max="zoomMax"
          :step="0.1"
          :precision="1"
          suffix="×"
          aria-label="卡片缩放"
        />
      </SettingRow>
      <SettingRow label="缩放滑块最大值" setting-key="zoomMax">
        <el-input-number
          v-model="zoomMax"
          :min="ZOOM_MAX_MIN"
          :max="ZOOM_MAX_MAX"
          controls-position="right"
          class="num-input"
        />
      </SettingRow>
      <SettingRow label="记忆缩放" setting-key="rememberZoom">
        <el-switch v-model="rememberZoom" aria-label="记忆缩放" />
      </SettingRow>
    </SettingCard>
  </div>
</template>
