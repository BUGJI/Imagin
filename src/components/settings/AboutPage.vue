<script setup lang="ts">
import { computed } from 'vue'
import { Download, ExternalLink, RefreshCw, RotateCw } from 'lucide-vue-next'

import { t } from '../../i18n'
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
      return t('settings.about.status.checking')
    case 'update':
      return updateState.latestVersion
        ? t('settings.about.status.updateFoundVersion', {
            version: updateState.latestVersion,
            current: currentVersion.value,
          })
        : t('settings.about.status.updateFound')
    case 'downloading': {
      const percent = downloadPercent.value
      if (percent === null) {
        const downloaded =
          updateState.downloadedBytes > 0 ? ` ${formatBytes(updateState.downloadedBytes)}` : ''
        return t('settings.about.status.downloading', { size: downloaded })
      }
      const size = updateState.totalBytes
        ? t('settings.about.status.downloadingSize', {
            downloaded: formatBytes(updateState.downloadedBytes),
            total: formatBytes(updateState.totalBytes),
          })
        : ''
      return t('settings.about.status.downloadingPercent', { percent, size })
    }
    case 'installing':
      return t('settings.about.status.installing')
    case 'installed':
      return t('settings.about.status.installed')
    case 'latest':
      return t('settings.about.status.latest')
    case 'no-release':
      return t('settings.about.status.noRelease')
    case 'error':
      return t('settings.about.status.checkFailed', {
        error: updateState.error ?? t('settings.about.status.unknownError'),
      })
    default:
      return autoCheckUpdates.value
        ? t('settings.about.status.autoCheckOn')
        : t('settings.about.status.autoCheckOff')
  }
})

const installButtonText = computed(() => {
  if (updateState.status === 'downloading') {
    return downloadPercent.value !== null
      ? t('settings.about.downloadButton', { percent: downloadPercent.value })
      : t('settings.about.downloadingButton')
  }
  if (updateState.status === 'installing') return t('settings.about.installingButton')
  return updateState.installError
    ? t('settings.about.retryInstall')
    : t('settings.about.installUpdate')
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
          <div class="about-version">{{ t('settings.about.version', { version: currentVersion }) }}</div>
        </div>
      </div>
      <p class="about-desc">{{ t('settings.about.desc') }}</p>
      <div class="about-tags">
        <el-tag effect="plain">Tauri 2</el-tag>
        <el-tag effect="plain">Rust</el-tag>
        <el-tag effect="plain">Vue 3</el-tag>
        <el-tag effect="plain">TypeScript</el-tag>
        <el-tag effect="plain">Element Plus</el-tag>
        <el-tag effect="plain">SQLite</el-tag>
      </div>
    </div>

    <SettingCard :title="t('settings.about.updatesCard')">
      <SettingRow
        :label="t('settings.about.autoCheck')"
        :desc="t('settings.about.autoCheckDesc')"
        setting-key="autoCheckUpdates"
      >
        <el-switch v-model="autoCheckUpdates" :aria-label="t('settings.about.autoCheck')" />
      </SettingRow>
      <SettingRow
        :label="t('settings.about.interval')"
        :desc="t('settings.about.intervalDesc')"
        setting-key="updateCheckInterval"
      >
        <el-select
          v-model="updateCheckInterval"
          class="root-setting-select"
          :disabled="!autoCheckUpdates"
          :aria-label="t('settings.about.interval')"
        >
          <el-option
            v-for="option in UPDATE_CHECK_INTERVAL_OPTIONS"
            :key="option.value"
            :value="option.value"
            :label="t(`update.intervals.${option.value}`)"
          />
        </el-select>
      </SettingRow>
      <SettingRow
        :label="t('settings.about.updateMode')"
        :desc="t('settings.about.updateModeDesc')"
        setting-key="updateMode"
      >
        <el-radio-group
          v-model="updateMode"
          :disabled="updateBusy"
          :aria-label="t('settings.about.updateMode')"
        >
          <el-radio-button
            v-for="option in UPDATE_MODE_OPTIONS"
            :key="option.value"
            :value="option.value"
          >
            {{ t(`update.modes.${option.value}`) }}
          </el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow :label="t('settings.about.checkUpdates')">
        <template #desc>
          <span :class="statusClass">{{ statusText }}</span>
          <div v-if="showProgress && downloadPercent !== null" class="update-progress">
            <el-progress
              :percentage="downloadPercent"
              :show-text="false"
              :stroke-width="4"
              :aria-label="t('settings.about.progressAria')"
            />
          </div>
          <div
            v-if="updateState.installError"
            class="update-note update-note-error"
          >
            {{ t('settings.about.installFailed', { error: updateState.installError }) }}
          </div>
          <div
            v-else-if="hasUpdate && updateState.source === 'release' && updateState.fallbackReason"
            class="update-note"
            :title="updateState.fallbackReason"
          >
            {{ t('settings.about.fallbackNote') }}
          </div>
        </template>
        <div class="update-actions">
          <template v-if="inAppUpdate">
            <el-button v-if="updateState.installError" @click="onOpenReleasePage">
              <ExternalLink :size="14" />
              <span>{{ t('settings.about.openRelease') }}</span>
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
            <span>{{ t('settings.about.viewRelease') }}</span>
          </el-button>
          <el-button v-if="updateState.status === 'installed'" type="primary" @click="onRestart">
            <RotateCw :size="14" />
            <span>{{ t('settings.about.restart') }}</span>
          </el-button>
          <el-button :loading="checking" :disabled="updateBusy" @click="onCheck">
            <RefreshCw v-if="!checking" :size="14" />
            <span>{{ t('settings.about.checkUpdates') }}</span>
          </el-button>
        </div>
      </SettingRow>
    </SettingCard>
  </div>
</template>
