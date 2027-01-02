<script setup lang="ts">
import { t } from '../../i18n'
import {
  COLUMN_BASE_WIDTH,
  ZOOM_MAX_MAX,
  ZOOM_MAX_MIN,
  ZOOM_MIN,
  imageTallCap,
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
      :title="t('settings.pages.grid')"
      :keys="['viewMode', 'imageTallCap', 'itemZoom', 'zoomMax', 'rememberZoom']"
    />

    <SettingCard :title="t('settings.grid.cardTitle')">
      <SettingRow :label="t('settings.grid.viewMode')" setting-key="viewMode">
        <el-radio-group v-model="viewMode" :aria-label="t('settings.grid.viewMode')">
          <el-radio-button value="masonry">{{ t('settings.grid.masonry') }}</el-radio-button>
          <el-radio-button value="grid">{{ t('settings.grid.grid') }}</el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow
        :label="t('settings.grid.tallCap')"
        :desc="t('settings.grid.tallCapDesc')"
        setting-key="imageTallCap"
      >
        <el-switch v-model="imageTallCap" :aria-label="t('settings.grid.tallCap')" />
      </SettingRow>
      <SettingRow :label="t('settings.grid.cardScale')" setting-key="itemZoom">
        <template #desc>
          {{ t('settings.grid.cardScaleDesc', { px: Math.round(COLUMN_BASE_WIDTH / itemZoom) }) }}
        </template>
        <SettingSlider
          v-model="itemZoom"
          :min="ZOOM_MIN"
          :max="zoomMax"
          :step="0.1"
          :precision="1"
          suffix="×"
          :aria-label="t('settings.grid.cardScale')"
        />
      </SettingRow>
      <SettingRow :label="t('settings.grid.zoomMax')" setting-key="zoomMax">
        <el-input-number
          v-model="zoomMax"
          :min="ZOOM_MAX_MIN"
          :max="ZOOM_MAX_MAX"
          controls-position="right"
          class="num-input"
        />
      </SettingRow>
      <SettingRow :label="t('settings.grid.rememberZoom')" setting-key="rememberZoom">
        <el-switch v-model="rememberZoom" :aria-label="t('settings.grid.rememberZoom')" />
      </SettingRow>
    </SettingCard>
  </div>
</template>
