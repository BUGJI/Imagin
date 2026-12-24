<script setup lang="ts">
import {
  animationsEnabled,
  disableBlur,
  nativeTitlebar,
  sidebarCollapsed,
} from '../../stores/preferences'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      title="界面"
      :keys="[
        'animationsEnabled',
        'disableBlur',
        'nativeTitlebar',
        'sidebarCollapsed',
      ]"
    />

    <SettingCard title="界面行为">
      <SettingRow label="界面动画" setting-key="animationsEnabled">
        <el-switch v-model="animationsEnabled" aria-label="界面动画" />
      </SettingRow>
      <SettingRow
        label="关闭所有模糊"
        desc="关闭灯箱占位图与面板背景的模糊效果"
        setting-key="disableBlur"
      >
        <el-switch v-model="disableBlur" aria-label="关闭所有模糊" />
      </SettingRow>
      <SettingRow label="使用原生标题栏" desc="关闭时使用自绘标题栏" setting-key="nativeTitlebar">
        <el-switch v-model="nativeTitlebar" aria-label="使用原生标题栏" />
      </SettingRow>
      <SettingRow label="折叠侧栏" setting-key="sidebarCollapsed">
        <el-switch v-model="sidebarCollapsed" aria-label="折叠侧栏" />
      </SettingRow>
    </SettingCard>
  </div>
</template>
