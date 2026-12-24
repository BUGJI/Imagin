<script setup lang="ts">
import { animationsEnabled, sidebarCollapsed } from '../../stores/preferences'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      title="界面"
      desc="界面动画与侧栏显示方式，修改后自动保存。"
      :keys="['animationsEnabled', 'sidebarCollapsed']"
    />

    <SettingCard title="界面行为">
      <SettingRow label="界面动画" desc="关闭过渡与循环动画">
        <el-switch v-model="animationsEnabled" aria-label="界面动画" />
      </SettingRow>
      <SettingRow label="折叠侧栏" desc="隐藏左侧文件夹与目录栏">
        <el-switch v-model="sidebarCollapsed" aria-label="折叠侧栏" />
      </SettingRow>
    </SettingCard>
  </div>
</template>
