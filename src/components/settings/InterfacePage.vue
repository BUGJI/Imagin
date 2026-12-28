<script setup lang="ts">
import { t } from '../../i18n'
import { language } from '../../stores/locale'
import {
  animationsEnabled,
  closeBehavior,
  disableBlur,
  nativeTitlebar,
  rememberWindowState,
  sidebarCollapsed,
} from '../../stores/preferences'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      :title="t('settings.pages.interface')"
      :keys="[
        'language',
        'animationsEnabled',
        'disableBlur',
        'nativeTitlebar',
        'rememberWindowState',
        'closeBehavior',
        'sidebarCollapsed',
      ]"
    />

    <SettingCard :title="t('settings.interface.languageCard')">
      <SettingRow
        :label="t('settings.interface.language')"
        :desc="t('settings.interface.languageDesc')"
        setting-key="language"
      >
        <el-radio-group
          v-model="language"
          :aria-label="t('settings.interface.languageAria')"
        >
          <el-radio-button value="system">
            {{ t('settings.interface.languageSystem') }}
          </el-radio-button>
          <el-radio-button value="zh-CN">
            {{ t('settings.interface.languageZhCN') }}
          </el-radio-button>
          <el-radio-button value="en-US">
            {{ t('settings.interface.languageEnUS') }}
          </el-radio-button>
        </el-radio-group>
      </SettingRow>
    </SettingCard>

    <SettingCard :title="t('settings.interface.behaviorCard')">
      <SettingRow
        :label="t('settings.interface.animations')"
        setting-key="animationsEnabled"
      >
        <el-switch
          v-model="animationsEnabled"
          :aria-label="t('settings.interface.animations')"
        />
      </SettingRow>
      <SettingRow
        :label="t('settings.interface.disableBlur')"
        :desc="t('settings.interface.disableBlurDesc')"
        setting-key="disableBlur"
      >
        <el-switch
          v-model="disableBlur"
          :aria-label="t('settings.interface.disableBlur')"
        />
      </SettingRow>
      <SettingRow
        :label="t('settings.interface.collapseSidebar')"
        setting-key="sidebarCollapsed"
      >
        <el-switch
          v-model="sidebarCollapsed"
          :aria-label="t('settings.interface.collapseSidebar')"
        />
      </SettingRow>
    </SettingCard>

    <SettingCard :title="t('settings.interface.windowCard')">
      <SettingRow
        :label="t('settings.interface.nativeTitlebar')"
        :desc="t('settings.interface.nativeTitlebarDesc')"
        setting-key="nativeTitlebar"
      >
        <el-switch
          v-model="nativeTitlebar"
          :aria-label="t('settings.interface.nativeTitlebar')"
        />
      </SettingRow>
      <SettingRow
        :label="t('settings.interface.rememberWindowState')"
        :desc="t('settings.interface.rememberWindowStateDesc')"
        setting-key="rememberWindowState"
      >
        <el-switch
          v-model="rememberWindowState"
          :aria-label="t('settings.interface.rememberWindowState')"
        />
      </SettingRow>
      <SettingRow
        :label="t('settings.interface.closeBehavior')"
        :desc="t('settings.interface.closeBehaviorDesc')"
        setting-key="closeBehavior"
      >
        <el-radio-group
          v-model="closeBehavior"
          :aria-label="t('settings.interface.closeBehavior')"
        >
          <el-radio-button value="ask">
            {{ t('settings.interface.closeAsk') }}
          </el-radio-button>
          <el-radio-button value="close">
            {{ t('settings.interface.closeDirect') }}
          </el-radio-button>
          <el-radio-button value="minimizeToTray">
            {{ t('settings.interface.closeToTray') }}
          </el-radio-button>
        </el-radio-group>
      </SettingRow>
    </SettingCard>
  </div>
</template>
