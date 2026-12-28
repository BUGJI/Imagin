<script setup lang="ts">
import { t } from '../../i18n'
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
      :title="t('settings.pages.lightbox')"
      :keys="['lightboxWheelAction', 'lightboxZoomMin', 'lightboxZoomMax', 'lightboxZoomStep']"
    />

    <SettingCard :title="t('settings.lightboxPage.interactionCard')">
      <SettingRow
        :label="t('settings.lightboxPage.wheel')"
        setting-key="lightboxWheelAction"
      >
        <el-radio-group v-model="wheelAction" :aria-label="t('settings.lightboxPage.wheelAria')">
          <el-radio-button value="zoom">{{ t('settings.lightboxPage.wheelZoom') }}</el-radio-button>
          <el-radio-button value="navigate">
            {{ t('settings.lightboxPage.wheelNavigate') }}
          </el-radio-button>
        </el-radio-group>
      </SettingRow>
    </SettingCard>

    <SettingCard :title="t('settings.lightboxPage.zoomCard')">
      <SettingRow
        :label="t('settings.lightboxPage.zoomMin')"
        :desc="t('settings.lightboxPage.zoomMinDesc')"
        setting-key="lightboxZoomMin"
      >
        <el-input-number
          v-model="lightboxZoomMin"
          :min="0.1"
          :max="100"
          :step="0.1"
          :precision="1"
          controls-position="right"
          class="num-input"
          :aria-label="t('settings.lightboxPage.zoomMinAria')"
        />
      </SettingRow>
      <SettingRow
        :label="t('settings.lightboxPage.zoomMax')"
        setting-key="lightboxZoomMax"
      >
        <el-input-number
          v-model="lightboxZoomMax"
          :min="0.1"
          :max="100"
          :step="1"
          :precision="1"
          controls-position="right"
          class="num-input"
          :aria-label="t('settings.lightboxPage.zoomMaxAria')"
        />
      </SettingRow>
      <SettingRow
        :label="t('settings.lightboxPage.zoomStep')"
        :desc="t('settings.lightboxPage.zoomStepDesc')"
        setting-key="lightboxZoomStep"
      >
        <el-input-number
          v-model="lightboxZoomStep"
          :min="1.01"
          :max="2"
          :step="0.05"
          :precision="2"
          controls-position="right"
          class="num-input"
          :aria-label="t('settings.lightboxPage.zoomStepAria')"
        />
      </SettingRow>
    </SettingCard>
  </div>
</template>
