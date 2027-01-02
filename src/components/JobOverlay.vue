<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { LoaderCircle, Minus, Pause, Play, Square } from 'lucide-vue-next'

import { t, tp } from '../i18n'
import { useJobView } from '../composables/useJobView'
import { cancelJob, job, minimizeJob, overlayJob, pauseJob, resumeJob } from '../stores/job'

const dialogRef = ref<HTMLDivElement | null>(null)
let previouslyFocused: HTMLElement | null = null
let wasVisible = false

const visible = computed(() => overlayJob.value !== null)
const {
  paused,
  canPause,
  canCancel,
  canMinimize,
  percent,
  modeLabel,
  rootName,
  indeterminate,
  statusText,
  detailText,
  queuedCount,
  nextQueuedLabel,
} = useJobView()

const liveAnnouncement = computed(() => {
  if (job.cancelling) return t('jobOverlay.cancelling')
  if (paused.value) return t('jobOverlay.paused')
  return modeLabel.value
})

watch(
  visible,
  async (open) => {
    if (open) {
      previouslyFocused = document.activeElement instanceof HTMLElement ? document.activeElement : null
      await nextTick()
      dialogRef.value?.focus({ preventScroll: true })
    } else if (wasVisible) {
      const previous = previouslyFocused
      previouslyFocused = null
      if (previous && previous.isConnected) previous.focus({ preventScroll: true })
    }
    wasVisible = open
  },
  { immediate: true },
)

function onDialogKeydown(event: KeyboardEvent): void {
  if (event.key !== 'Tab') return
  event.preventDefault()
  const buttons = Array.from(
    dialogRef.value?.querySelectorAll<HTMLElement>('button:not([disabled])') ?? [],
  )
  if (buttons.length === 0) {
    dialogRef.value?.focus({ preventScroll: true })
    return
  }
  const current = document.activeElement
  const index = buttons.indexOf(current as HTMLElement)
  if (index < 0) {
    buttons[event.shiftKey ? buttons.length - 1 : 0]?.focus({ preventScroll: true })
    return
  }
  const next = (index + (event.shiftKey ? -1 : 1) + buttons.length) % buttons.length
  buttons[next]?.focus({ preventScroll: true })
}
</script>

<template>
  <Transition name="fade">
    <div
      v-if="visible"
      class="job-overlay"
      @wheel.prevent
      @touchmove.prevent
      @contextmenu.prevent
    >
      <div
        ref="dialogRef"
        class="job-dialog"
        :class="{ paused }"
        role="dialog"
        aria-modal="true"
        aria-labelledby="job-overlay-title"
        aria-describedby="job-overlay-desc"
        tabindex="-1"
        @keydown="onDialogKeydown"
      >
        <p class="sr-only" role="status" aria-live="polite">{{ liveAnnouncement }}</p>
        <div class="job-dialog-head">
          <span class="job-dialog-icon" aria-hidden="true">
            <Pause v-if="paused" :size="18" />
            <LoaderCircle v-else :size="18" class="spinning" />
          </span>
          <div class="job-dialog-titles">
            <h2 id="job-overlay-title">{{ modeLabel }}</h2>
            <p id="job-overlay-desc">
              {{ rootName ? t('jobOverlay.folderLabel', { name: rootName }) : t('jobOverlay.libraryCache') }}
            </p>
          </div>
          <el-button
            text
            circle
            size="small"
            class="job-dialog-minimize"
            :title="t('jobOverlay.minimizeTask')"
            :aria-label="t('jobOverlay.minimizeTask')"
            @click="minimizeJob"
          >
            <Minus :size="16" />
          </el-button>
        </div>

        <div class="job-dialog-body">
          <div class="job-dialog-status-row">
            <div class="job-dialog-status">{{ statusText }}</div>
            <span v-if="!indeterminate" class="job-dialog-percent">{{ percent }}%</span>
          </div>
          <div
            class="job-progress"
            :class="{ indeterminate, paused }"
            role="progressbar"
            aria-valuemin="0"
            aria-valuemax="100"
            :aria-valuenow="indeterminate ? undefined : percent"
            :aria-valuetext="indeterminate ? undefined : `${percent}%`"
          >
            <i
              :style="{
                width: indeterminate ? undefined : percent > 0 ? `max(${percent}%, 6px)` : '0%',
              }"
            ></i>
          </div>
          <div v-if="detailText || queuedCount > 0" class="job-dialog-meta">
            <span v-if="detailText">{{ detailText }}</span>
            <span v-if="queuedCount > 0" class="job-dialog-meta-queued">
              {{ t('jobDock.queuedNext', { label: nextQueuedLabel }) }}
              <template v-if="queuedCount > 1"> · {{ tp('jobOverlay.queued', queuedCount) }}</template>
            </span>
          </div>
        </div>

        <div class="job-dialog-actions">
          <el-button v-if="canMinimize" @click="minimizeJob">
            <Minus :size="13" />
            <span>{{ t('jobOverlay.minimizeTask') }}</span>
          </el-button>
          <el-tooltip v-else :content="t('jobOverlay.minimizeDisabled')" placement="top">
            <span class="job-dialog-action-wrap">
              <el-button disabled>
                <Minus :size="13" />
                <span>{{ t('jobOverlay.minimizeTask') }}</span>
              </el-button>
            </span>
          </el-tooltip>
          <el-button
            v-if="canPause"
            type="primary"
            :loading="job.pauseBusy"
            :disabled="job.cancelling"
            @click="paused ? resumeJob() : pauseJob()"
          >
            <Play v-if="paused && !job.pauseBusy" :size="13" />
            <Pause v-else-if="!job.pauseBusy" :size="13" />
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
            type="danger"
            plain
            :loading="job.cancelling"
            @click="cancelJob"
          >
            <Square v-if="!job.cancelling" :size="13" />
            <span>{{ job.cancelling ? t('jobOverlay.cancelling') : t('jobOverlay.cancelTask') }}</span>
          </el-button>
        </div>
      </div>
    </div>
  </Transition>
</template>
