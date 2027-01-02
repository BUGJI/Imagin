import { computed } from 'vue'

import { t, tp } from '../i18n'
import { canMinimizeMode, job } from '../stores/job'
import { library } from '../stores/library'
import { rootDisplayName } from '../stores/rootPrefs'

export type JobSettingsSection = 'ocr' | 'embedding'

/** 任务遮罩与后台任务卡共用的进度、状态文案与按钮可用状态 */
export function useJobView() {
  const phase = computed(() => job.progress?.phase ?? job.running?.phase ?? 'scan')
  const paused = computed(() => job.running?.paused === true || job.progress?.paused === true)
  const canPause = computed(
    () =>
      !!job.running &&
      job.running.mode !== 'ocr-clear' &&
      job.running.mode !== 'embed-clear' &&
      phase.value !== 'refresh',
  )
  const canCancel = computed(
    () =>
      !!job.running &&
      job.running.mode !== 'ocr-clear' &&
      job.running.mode !== 'embed-clear',
  )
  const canMinimize = computed(
    () => !!job.running && canMinimizeMode(job.running.mode),
  )

  const percent = computed(() => {
    const progress = job.progress
    if (!progress || progress.phase === 'scan' || progress.total <= 0) return 0
    return Math.min(100, Math.max(0, Math.round((progress.processed / progress.total) * 100)))
  })

  const modeLabel = computed(() => {
    const mode = job.running?.mode
    return mode ? t(`jobs.modes.${mode}`) : ''
  })

  const rootName = computed(() => {
    const rootId = job.running?.rootId
    if (rootId === undefined) return ''
    const root = library.roots.find((item) => item.id === rootId)
    return root ? rootDisplayName(root) : ''
  })

  const indeterminate = computed(
    () =>
      phase.value === 'scan' ||
      phase.value === 'refresh' ||
      (phase.value === 'ocr' && !job.progress?.total) ||
      (phase.value === 'embed' &&
        (!job.progress?.total || job.running?.mode === 'embed-clear')),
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
    })
  })

  const detailText = computed(() => {
    const p = job.progress
    if (p && phase.value === 'ocr') {
      return t('ocr.details', {
        found: p.succeeded,
        empty: p.processed - p.succeeded - p.failed,
        failed: p.failed,
      })
    }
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

  const queuedCount = computed(() => job.queue.length)
  const nextQueuedLabel = computed(() => {
    const next = job.queue[0]
    return next ? t(`jobs.modes.${next.mode}`) : ''
  })
  const settingsSection = computed<JobSettingsSection | null>(() => {
    const mode = job.running?.mode
    if (!mode) return null
    if (mode.startsWith('ocr')) return 'ocr'
    if (mode.startsWith('embed')) return 'embedding'
    return null
  })

  return {
    phase,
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
    settingsSection,
  }
}
