<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { LoaderCircle, Pause, Play, Square } from 'lucide-vue-next'

import { t, tp } from '../i18n'
import { cancelJob, job, pauseJob, resumeJob } from '../stores/job'
import { library } from '../stores/library'
import { rootDisplayName } from '../stores/rootPrefs'

const dialogRef = ref<HTMLDivElement | null>(null)
let previouslyFocused: HTMLElement | null = null
let wasVisible = false

const visible = computed(() => job.running !== null)
const phase = computed(() => job.progress?.phase ?? job.running?.phase ?? 'scan')
const paused = computed(() => job.running?.paused === true || job.progress?.paused === true)
const canPause = computed(
  () =>
    !!job.running &&
    job.running.mode !== 'ocr-clear' &&
    job.running.mode !== 'embed-clear' &&
    phase.value !== 'refresh',
)

const percent = computed(() => {
  const progress = job.progress
  if (!progress || progress.phase === 'scan' || progress.total <= 0) return 0
  return Math.min(100, Math.max(0, Math.round((progress.processed / progress.total) * 100)))
})

const modeLabel = computed(() => {
  const mode = job.running?.mode
  if (!mode) return ''
  return t(`jobs.modes.${mode}`)
})

const rootName = computed(() => {
  const rootId = job.running?.rootId
  if (rootId === undefined) return ''
  const root = library.roots.find((item) => item.id === rootId)
  return root ? rootDisplayName(root) : ''
})

const indeterminate = computed(() =>
  phase.value === 'scan' ||
  phase.value === 'refresh' ||
  (phase.value === 'ocr' && !job.progress?.total) ||
  (phase.value === 'embed' && (!job.progress?.total || job.running?.mode === 'embed-clear')),
)

const statusText = computed(() => {
  if (!job.running) return ''
  if (paused.value) return t('jobOverlay.paused')
  const p = job.progress
  if (phase.value === 'refresh') {
    return t('jobOverlay.refreshing')
  }
  if (phase.value === 'ocr') {
    if (job.running.mode === 'ocr-clear') return t('jobs.modes.ocr-clear')
    return p?.total ? t('ocr.progress', { processed: p.processed, total: p.total }) : t('ocr.preparing')
  }
  if (phase.value === 'embed') {
    if (job.running.mode === 'embed-clear') return t('jobs.modes.embed-clear')
    return p?.total
      ? t('embedding.progress', { processed: p.processed, total: p.total })
      : t('embedding.preparingJob')
  }
  if (phase.value === 'scan') {
    const errors = p?.scanErrors ? tp('jobOverlay.scanErrors', p.scanErrors) : ''
    return `${t('jobOverlay.scanning', { found: p?.processed ?? 0 })}${errors}`
  }
  if (phase.value === 'scan-cache' || phase.value === 'clean') {
    const label =
      phase.value === 'scan-cache'
        ? t('jobOverlay.scanningCache')
        : t('jobOverlay.cleaningCache')
    const errors = p?.scanErrors ? tp('jobOverlay.scanErrorsCache', p.scanErrors) : ''
    return `${label} · ${p?.processed ?? 0} / ${p?.total ?? 0}${errors}`
  }
  return t('jobOverlay.generating', {
    processed: p?.processed ?? 0,
    total: p?.total ?? 0,
    percent: percent.value,
  })
})

const detailText = computed(() => {
  const p = job.progress
  if (p && phase.value === 'ocr') return t('ocr.details', {
    found: p.succeeded, empty: p.processed - p.succeeded - p.failed, failed: p.failed,
  })
  if (p && phase.value === 'embed') {
    if (paused.value) return t('jobOverlay.pauseHint')
    const parts: string[] = []
    if (p.succeeded > 0) parts.push(t('jobOverlay.succeeded', { count: p.succeeded }))
    if (p.failed > 0) parts.push(t('jobOverlay.failed', { count: p.failed }))
    if ((p.skipped ?? 0) > 0) parts.push(t('jobOverlay.embedSkipped', { count: p.skipped }))
    return parts.join(' · ')
  }
  if (phase.value !== 'thumb' || !p) return ''
  const parts: string[] = []
  if (p.succeeded > 0) parts.push(t('jobOverlay.succeeded', { count: p.succeeded }))
  if (p.failed > 0) parts.push(t('jobOverlay.failed', { count: p.failed }))
  if (p.thumbSkipped > 0) parts.push(t('jobOverlay.skipped', { count: p.thumbSkipped }))
  return parts.join(' · ')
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
        role="dialog"
        aria-modal="true"
        aria-labelledby="job-overlay-title"
        aria-describedby="job-overlay-desc"
        tabindex="-1"
        @keydown="onDialogKeydown"
      >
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
        </div>

        <div class="job-dialog-body">
          <div class="job-dialog-status" role="status" aria-live="polite">{{ statusText }}</div>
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
          <div v-if="detailText || job.queue.length > 0" class="job-dialog-meta">
            <span v-if="detailText">{{ detailText }}</span>
            <span v-if="job.queue.length > 0">
              {{ tp('jobOverlay.queued', job.queue.length) }}
            </span>
          </div>
        </div>

        <div class="job-dialog-actions">
          <el-button
            v-if="canPause"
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
            v-if="job.running?.mode !== 'ocr-clear' && job.running?.mode !== 'embed-clear'"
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
