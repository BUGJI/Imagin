<script setup lang="ts">
import { computed } from 'vue'
import { LoaderCircle, Maximize2, Pause, Play, Settings2, Square } from 'lucide-vue-next'

import { t, tp } from '../i18n'
import { useJobView, type JobSettingsSection } from '../composables/useJobView'
import { cancelJob, job, pauseJob, restoreJob, resumeJob } from '../stores/job'

withDefaults(
  defineProps<{
    /** 嵌入通知面板时去掉外层卡片边框与背景 */
    embedded?: boolean
  }>(),
  { embedded: false },
)

const emit = defineEmits<{
  (e: 'open-settings', section: JobSettingsSection): void
}>()

const {
  paused,
  canPause,
  canCancel,
  percent,
  modeLabel,
  rootName,
  indeterminate,
  statusText,
  detailText,
  queuedCount,
  nextQueuedLabel,
  settingsSection,
} = useJobView()

const subtitle = computed(() =>
  rootName.value
    ? t('jobOverlay.folderLabel', { name: rootName.value })
    : t('jobOverlay.libraryCache'),
)

function openSettings(): void {
  const section = settingsSection.value
  if (section) emit('open-settings', section)
}
</script>

<template>
  <div class="job-card" :class="{ embedded: embedded }">
    <div class="job-card-head">
      <span class="job-card-icon" aria-hidden="true">
        <Pause v-if="paused" :size="15" />
        <LoaderCircle v-else :size="15" class="spinning" />
      </span>
      <div class="job-card-titles">
        <h3>{{ modeLabel }}</h3>
        <p>{{ subtitle }}</p>
      </div>
      <el-button
        v-if="job.minimized"
        text
        circle
        size="small"
        class="job-card-icon-btn"
        :title="t('jobDock.restore')"
        :aria-label="t('jobDock.restore')"
        @click="restoreJob"
      >
        <Maximize2 :size="14" />
      </el-button>
      <slot name="header-actions" />
    </div>

    <div class="job-card-body">
      <div class="job-card-status" role="status" aria-live="polite">
        {{ statusText }}<template v-if="!indeterminate"> · {{ percent }}%</template>
      </div>
      <div
        class="job-progress"
        :class="{ indeterminate, paused }"
        role="progressbar"
        aria-valuemin="0"
        aria-valuemax="100"
        :aria-valuenow="indeterminate ? undefined : percent"
      >
        <i :style="{ width: indeterminate ? undefined : `${percent}%` }"></i>
      </div>
      <div v-if="detailText || queuedCount > 0" class="job-card-meta">
        <span v-if="detailText">{{ detailText }}</span>
        <span v-if="queuedCount > 0">
          {{ t('jobDock.queuedNext', { label: nextQueuedLabel }) }}
          <template v-if="queuedCount > 1"> · {{ tp('jobOverlay.queued', queuedCount) }}</template>
        </span>
      </div>
    </div>

    <div v-if="canPause || canCancel || settingsSection" class="job-card-actions">
      <el-button
        v-if="settingsSection"
        link
        type="primary"
        size="small"
        class="job-card-settings"
        @click="openSettings"
      >
        <Settings2 :size="13" />
        <span>{{ t('jobDock.openSettings') }}</span>
      </el-button>
      <span class="job-card-spacer"></span>
      <el-button
        v-if="canPause"
        size="small"
        :loading="job.pauseBusy"
        :disabled="job.cancelling"
        @click="paused ? resumeJob() : pauseJob()"
      >
        <Play v-if="paused && !job.pauseBusy" :size="12" />
        <Pause v-else-if="!job.pauseBusy" :size="12" />
        <span>
          {{
            job.pauseBusy
              ? paused
                ? t('jobOverlay.resuming')
                : t('jobOverlay.pausing')
              : paused
                ? t('jobOverlay.resumeTask')
                : t('jobOverlay.pauseTask')
          }}
        </span>
      </el-button>
      <el-button
        v-if="canCancel"
        size="small"
        type="danger"
        plain
        :loading="job.cancelling"
        @click="cancelJob"
      >
        <Square v-if="!job.cancelling" :size="12" />
        <span>{{ job.cancelling ? t('jobOverlay.cancelling') : t('jobOverlay.cancelTask') }}</span>
      </el-button>
    </div>
  </div>
</template>
