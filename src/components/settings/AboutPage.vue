<script setup lang="ts">
import { computed } from 'vue'
import { Download, ExternalLink, RefreshCw, RotateCw } from 'lucide-vue-next'

import { appVersion } from '../../stores/library'
import {
  autoCheckUpdates,
  updateCheckInterval,
  updateMode,
} from '../../stores/preferences'
import {
  checkForUpdates,
  installUpdate,
  openReleasePage,
  restartToUpdate,
  updateState,
} from '../../stores/updater'
import {
  UPDATE_CHECK_INTERVAL_OPTIONS,
  UPDATE_MODE_OPTIONS,
} from '../../utils/updatePolicy'
import SettingCard from './SettingCard.vue'
import SettingRow from './SettingRow.vue'

const currentVersion = computed(() => appVersion.value || updateState.currentVersion || '0.1.0')
const checking = computed(() => updateState.status === 'checking')
const hasUpdate = computed(() => updateState.status === 'update')
const inAppUpdate = computed(() => hasUpdate.value && updateState.source === 'inApp')
const downloading = computed(
  () => updateState.status === 'downloading' || updateState.status === 'installing',
)
const updateBusy = computed(() => downloading.value || updateState.status === 'installed')

const downloadPercent = computed<number | null>(() => {
  const total = updateState.totalBytes
  if (!total || total <= 0) return null
  return Math.min(100, Math.round((updateState.downloadedBytes / total) * 100))
})

const showProgress = computed(
  () =>
    updateState.status === 'downloading' ||
    updateState.status === 'installing' ||
    updateState.status === 'installed',
)

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`
  return `${bytes} B`
}

const statusText = computed(() => {
  switch (updateState.status) {
    case 'checking':
      return '正在检查更新…'
    case 'update':
      return updateState.latestVersion
        ? `发现新版本 v${updateState.latestVersion}（当前 v${currentVersion.value}）`
        : '发现新版本'
    case 'downloading': {
      const percent = downloadPercent.value
      if (percent === null) {
        const downloaded =
          updateState.downloadedBytes > 0 ? ` ${formatBytes(updateState.downloadedBytes)}` : ''
        return `正在下载更新${downloaded}…`
      }
      const size = updateState.totalBytes
        ? `（${formatBytes(updateState.downloadedBytes)} / ${formatBytes(updateState.totalBytes)}）`
        : ''
      return `正在下载更新 ${percent}%${size}`
    }
    case 'installing':
      return '下载完成，正在安装更新…'
    case 'installed':
      return '更新已安装，重启应用后生效'
    case 'latest':
      return '当前已是最新版本'
    case 'no-release':
      return '远端暂未发布 Release'
    case 'error':
      return `检查失败：${updateState.error ?? '未知错误'}`
    default:
      return autoCheckUpdates.value
        ? '启动时及按设定时机自动检测 GitHub Release 是否有新版本'
        : '自动检查已关闭，可手动检查更新'
  }
})

const installButtonText = computed(() => {
  if (updateState.status === 'downloading') {
    return downloadPercent.value !== null ? `下载中 ${downloadPercent.value}%` : '下载中…'
  }
  if (updateState.status === 'installing') return '正在安装…'
  return updateState.installError ? '重试下载并安装' : '下载并安装更新'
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

function onInstallUpdate(): void {
  void installUpdate()
}

function onRestart(): void {
  void restartToUpdate()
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
        desc="按检测时机自动检测 GitHub Release 是否有新版本"
        setting-key="autoCheckUpdates"
      >
        <el-switch v-model="autoCheckUpdates" aria-label="自动检查更新" />
      </SettingRow>
      <SettingRow
        label="检测时机"
        desc="自动检查的时间间隔；仅启动时只在本应用启动后检查一次"
        setting-key="updateCheckInterval"
      >
        <el-select
          v-model="updateCheckInterval"
          class="root-setting-select"
          :disabled="!autoCheckUpdates"
          aria-label="检测时机"
        >
          <el-option
            v-for="option in UPDATE_CHECK_INTERVAL_OPTIONS"
            :key="option.value"
            :value="option.value"
            :label="option.label"
          />
        </el-select>
      </SettingRow>
      <SettingRow
        label="更新方式"
        desc="应用内更新会下载并安装签名更新包；不可用时自动回退到发布页"
        setting-key="updateMode"
      >
        <el-radio-group v-model="updateMode" :disabled="updateBusy" aria-label="更新方式">
          <el-radio-button
            v-for="option in UPDATE_MODE_OPTIONS"
            :key="option.value"
            :value="option.value"
          >
            {{ option.label }}
          </el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow label="检查更新">
        <template #desc>
          <span :class="statusClass">{{ statusText }}</span>
          <div v-if="showProgress && downloadPercent !== null" class="update-progress">
            <el-progress
              :percentage="downloadPercent"
              :show-text="false"
              :stroke-width="4"
              aria-label="更新下载进度"
            />
          </div>
          <div
            v-if="updateState.installError"
            class="update-note update-note-error"
          >
            上次安装失败：{{ updateState.installError }}，可重试或打开发布页
          </div>
          <div
            v-else-if="hasUpdate && updateState.source === 'release' && updateState.fallbackReason"
            class="update-note"
            :title="updateState.fallbackReason"
          >
            应用内更新暂不可用，已回退到发布页
          </div>
        </template>
        <div class="update-actions">
          <template v-if="inAppUpdate">
            <el-button v-if="updateState.installError" @click="onOpenReleasePage">
              <ExternalLink :size="14" />
              <span>打开发布页</span>
            </el-button>
            <el-button
              type="primary"
              :loading="downloading"
              :disabled="downloading"
              @click="onInstallUpdate"
            >
              <Download v-if="!downloading" :size="14" />
              <span>{{ installButtonText }}</span>
            </el-button>
          </template>
          <el-button v-else-if="hasUpdate" type="primary" @click="onOpenReleasePage">
            <ExternalLink :size="14" />
            <span>查看发布页</span>
          </el-button>
          <el-button v-if="updateState.status === 'installed'" type="primary" @click="onRestart">
            <RotateCw :size="14" />
            <span>重启并完成更新</span>
          </el-button>
          <el-button :loading="checking" :disabled="updateBusy" @click="onCheck">
            <RefreshCw v-if="!checking" :size="14" />
            <span>检查更新</span>
          </el-button>
        </div>
      </SettingRow>
    </SettingCard>
  </div>
</template>
