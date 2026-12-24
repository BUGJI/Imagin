<script setup lang="ts">
import { computed } from 'vue'
import { ExternalLink, RefreshCw } from 'lucide-vue-next'

import { appVersion } from '../../stores/library'
import { autoCheckUpdates } from '../../stores/preferences'
import { checkForUpdates, openReleasePage, updateState } from '../../stores/updater'
import SettingCard from './SettingCard.vue'
import SettingRow from './SettingRow.vue'

const currentVersion = computed(() => appVersion.value || updateState.currentVersion || '0.1.0')
const checking = computed(() => updateState.status === 'checking')
const hasUpdate = computed(() => updateState.status === 'update')

const statusText = computed(() => {
  switch (updateState.status) {
    case 'checking':
      return '正在检查远端 Release…'
    case 'update':
      return updateState.latestVersion
        ? `发现新版本 v${updateState.latestVersion}（当前 v${currentVersion.value}）`
        : '发现新版本'
    case 'latest':
      return '当前已是最新版本'
    case 'no-release':
      return '远端暂未发布 Release'
    case 'error':
      return `检查失败：${updateState.error ?? '未知错误'}`
    default:
      return autoCheckUpdates.value
        ? '启动时自动检测 GitHub Release 是否有新版本（每天最多检查一次）'
        : '自动检查已关闭，可手动检查更新'
  }
})

const statusClass = computed(() => ({
  'update-status-error': updateState.status === 'error',
  'update-status-available': hasUpdate.value,
}))

function onCheck(): void {
  void checkForUpdates({ manual: true })
}

function onOpenReleasePage(): void {
  void openReleasePage()
}
</script>

<template>
  <div class="settings-section about-section">
    <div class="settings-group about-group">
      <div class="about-card">
        <div class="about-logo" aria-hidden="true">
          <svg
            viewBox="0 0 24 24"
            width="24"
            height="24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <rect x="3" y="4" width="18" height="16" rx="3" />
            <circle cx="8.5" cy="9.5" r="1.25" fill="currentColor" stroke="none" />
            <path d="m4 16.5 4.5-4.5 3.5 3.5 3-3L20 17" />
          </svg>
        </div>
        <div>
          <div class="about-name">Imagin</div>
          <div class="about-version">版本 v{{ currentVersion }}</div>
        </div>
      </div>
      <p class="about-desc">本地图片浏览器</p>
      <div class="about-tags">
        <el-tag effect="plain">Tauri 2</el-tag>
        <el-tag effect="plain">Rust</el-tag>
        <el-tag effect="plain">Vue 3</el-tag>
        <el-tag effect="plain">TypeScript</el-tag>
        <el-tag effect="plain">Element Plus</el-tag>
        <el-tag effect="plain">SQLite</el-tag>
      </div>
    </div>

    <SettingCard title="更新">
      <SettingRow
        label="自动检查更新"
        desc="启动时自动检测 GitHub Release 是否有新版本"
        setting-key="autoCheckUpdates"
      >
        <el-switch v-model="autoCheckUpdates" aria-label="自动检查更新" />
      </SettingRow>
      <SettingRow label="检查更新">
        <template #desc>
          <span :class="statusClass">{{ statusText }}</span>
        </template>
        <div class="update-actions">
          <el-button v-if="hasUpdate" type="primary" @click="onOpenReleasePage">
            <ExternalLink :size="14" />
            <span>查看发布页</span>
          </el-button>
          <el-button :loading="checking" @click="onCheck">
            <RefreshCw v-if="!checking" :size="14" />
            <span>检查更新</span>
          </el-button>
        </div>
      </SettingRow>
    </SettingCard>
  </div>
</template>
