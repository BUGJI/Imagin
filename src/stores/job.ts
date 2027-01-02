import { computed, reactive } from 'vue'

import * as api from '../api/backend'
import type {
  CacheJobMode,
  EmbeddingJobTarget,
  JobDone,
  JobOutcome,
  JobProgress,
  RunningJob,
} from '../api/types'
import { t, tp } from '../i18n'
import { formatDuration } from '../utils/format'
import { queueJob, type QueuedJob } from '../utils/jobQueue'
import { flushLibraryChanges, onLibraryChanged } from './library'
import { ocrAuto, ocrEnabled, refreshOcrSearch } from './ocr'
import { errorText, toast } from './toast'

export type { QueuedJob } from '../utils/jobQueue'

/** 缓存任务模式的本地化名称 */
export function jobModeLabel(mode: CacheJobMode): string {
  return t(`jobs.modes.${mode}`)
}

export const job = reactive({
  initialized: false,
  running: null as RunningJob | null,
  progress: null as JobProgress | null,
  queue: [] as QueuedJob[],
  cancelling: false,
  pauseBusy: false,
  lastDone: null as JobDone | null,
  /** 用户是否把任务弹窗最小化到后台任务卡 */
  minimized: false,
})

/** OCR 与向量任务只写入缓存数据库，不改变索引/缩略图 */
export function isBackgroundMode(mode: CacheJobMode | null | undefined): boolean {
  return typeof mode === 'string' && (mode.startsWith('ocr') || mode.startsWith('embed'))
}

export function isBlockingMode(mode: CacheJobMode | null | undefined): boolean {
  return !!mode && !isBackgroundMode(mode)
}

/** 当前运行的阻塞型任务（缩略图/索引任务） */
export const blockingJob = computed(() =>
  job.running && isBlockingMode(job.running.mode) ? job.running : null,
)

/** 更新索引与重建缓存可能生成缩略图，必须保持弹窗避免前台加载影响缓存性能 */
export function canMinimizeMode(mode: CacheJobMode | null | undefined): boolean {
  return !!mode && mode !== 'update' && mode !== 'rebuild'
}

/** 当前显示为模态遮罩的任务；用户最小化后切换为后台任务卡 */
export const overlayJob = computed(() =>
  job.running && !(job.minimized && canMinimizeMode(job.running.mode)) ? job.running : null,
)

/** 当前最小化到后台任务卡的任务 */
export const minimizedJob = computed(() =>
  job.running && job.minimized && canMinimizeMode(job.running.mode) ? job.running : null,
)

let startInFlight = false
type Unlisten = () => void
type JobDoneListener = (done: JobDone) => void | Promise<void>
let unlisteners: Unlisten[] = []
let initialization: Promise<void> | null = null
const doneListeners = new Set<JobDoneListener>()

/** Register a listener called after a job finishes and library refreshes. */
export function onJobDone(listener: JobDoneListener): () => void {
  doneListeners.add(listener)
  return () => {
    doneListeners.delete(listener)
  }
}

function initialPhase(mode: CacheJobMode): string {
  if (mode.startsWith('ocr')) return 'ocr'
  if (mode.startsWith('embed')) return 'embed'
  if (mode === 'scan-cache') return 'scan-cache'
  if (mode === 'clean') return 'clean'
  return 'scan'
}

function zeroProgress(rootId: number, mode: CacheJobMode, phase: string): JobProgress {
  return {
    rootId,
    phase,
    mode,
    total: 0,
    processed: 0,
    succeeded: 0,
    failed: 0,
    skipped: 0,
    thumbSkipped: 0,
    unchanged: 0,
    added: 0,
    updated: 0,
    removed: 0,
    cleanedThumbs: 0,
    scanErrors: 0,
    paused: false,
    elapsedMs: 0,
  }
}

function handleProgress(p: JobProgress): void {
  // 同一时间后端只有一个任务；如果收到未知任务的事件，以事件为准更新状态。
  if (!job.running || job.running.rootId !== p.rootId) {
    job.running = { rootId: p.rootId, mode: p.mode, phase: p.phase, paused: p.paused }
  } else if (job.running.phase !== p.phase || job.running.paused !== p.paused) {
    job.running = { ...job.running, phase: p.phase, paused: p.paused }
  }
  job.progress = p
}

function outcomeOf(d: JobDone): JobOutcome {
  if (d.outcome) return d.outcome
  if (d.error) return 'failed'
  if (d.cancelled) return 'cancelled'
  return d.failed > 0 ? 'partialFailure' : 'completed'
}

async function handleDone(d: JobDone): Promise<void> {
  job.lastDone = d
  // 后端在任务完成事件之前发出图库变更事件：这里先完成列表刷新再关闭遮罩，
  // 保证遮罩关闭时卡片已拿到最新的缩略图状态，不会再请求一次原图。
  if (job.running && job.running.rootId === d.rootId) {
    job.running = { ...job.running, phase: 'refresh' }
  }
  job.progress = null
  job.cancelling = false
  job.pauseBusy = false
  const listeners = unlisteners
  await flushLibraryChanges()
  if (listeners !== unlisteners) return
  if (job.running && job.running.rootId === d.rootId) {
    job.running = null
  }

  const label = jobModeLabel(d.mode)
  if (d.mode.startsWith('ocr')) refreshOcrSearch()
  if (d.error) {
    toast.error(t('job.failed', { label, detail: errorText(d.error) }))
  } else if (d.mode === 'ocr-clear') {
    toast.success(t('ocr.cleared'))
  } else if (d.mode.startsWith('ocr')) {
    const text = t(d.cancelled ? 'ocr.stopped' : 'ocr.finished', {
      processed: d.processed, total: d.total, found: d.succeeded,
      empty: d.processed - d.succeeded - d.failed, failed: d.failed,
    })
    if (d.failed || d.cancelled) toast.info(text)
    else toast.success(text)
  } else if (d.mode.startsWith('embed')) {
    if (d.mode === 'embed-clear') {
      toast.success(t('embedding.cleared'))
    } else {
      const outcome = outcomeOf(d)
      const skipped = d.skipped ?? 0
      const skippedPart = skipped > 0 ? t('embedding.jobSkippedPart', { skipped }) : ''
      const text =
        t(outcome === 'cancelled' ? 'embedding.jobStopped' : 'embedding.jobFinished', {
          processed: d.processed,
          total: d.total,
          succeeded: d.succeeded,
          failed: d.failed,
        }) + skippedPart
      if (outcome === 'completed') toast.success(text)
      else toast.info(text)
    }
  } else if (d.cancelled) {
    const kept = d.succeeded > 0 ? tp('job.kept', d.succeeded) : ''
    const incomplete = !d.scanComplete ? t('job.cancelledIncomplete') : ''
    toast.info(t('job.cancelled', { label, kept, incomplete }))
  } else {
    const parts: string[] = []
    if (d.added) parts.push(t('job.partAdded', { count: d.added }))
    if (d.updated) parts.push(t('job.partUpdated', { count: d.updated }))
    if (d.removed) parts.push(t('job.partRemoved', { count: d.removed }))
    if (d.succeeded) {
      parts.push(
        d.mode === 'scan-cache'
          ? t('job.partReused', { count: d.succeeded })
          : t('job.partThumbs', { count: d.succeeded }),
      )
    }
    if (d.failed) parts.push(t('job.partFailed', { count: d.failed }))
    if (d.thumbSkipped) parts.push(t('job.partSkipped', { count: d.thumbSkipped }))
    if (d.cleanedThumbs) parts.push(t('job.partCleaned', { count: d.cleanedThumbs }))
    if (!d.scanComplete) parts.push(t('job.partIncomplete'))
    if (d.scanErrors) parts.push(t('job.partScanErrors', { count: d.scanErrors }))
    if (parts.length === 0) {
      toast.info(d.mode === 'scan-cache' ? t('job.noReusableThumbs') : t('job.indexUpToDate'))
    } else {
      let text = t('job.summary', {
        label,
        parts: parts.join(' · '),
        duration: formatDuration(d.elapsedMs),
      })
      const sample = d.scanErrorSamples[0]
      if (d.scanErrors > 0 && sample) {
        text += t('job.sampleSuffix', { sample })
      }
      if (d.failed > 0 || d.scanErrors > 0 || !d.scanComplete) toast.info(text)
      else toast.success(text)
    }
  }
  if (d.mode === 'update' && !d.error && !d.cancelled && d.scanComplete && ocrEnabled.value && ocrAuto.value) {
    const status = await api.ocrModel().catch(() => null)
    if (status?.installed && ocrEnabled.value && ocrAuto.value &&
        !job.queue.some((q) => q.rootId === d.rootId && q.mode.startsWith('ocr'))) {
      queueJob(job.queue, job.running, d.rootId, 'ocr')
    }
  }
  for (const listener of [...doneListeners]) {
    try {
      await listener(d)
    } catch (err) {
      console.error('Failed to run job-done listener', err)
    }
  }
  await pump()
}

async function pump(): Promise<void> {
  if (job.running || startInFlight || job.queue.length === 0) return
  // 发起请求时就出队，避免启动期间同一根目录的新任务被当成旧任务一起移除。
  const next = job.queue.shift()!
  startInFlight = true
  const phase = initialPhase(next.mode)
  // 先进入运行态：极短任务可能在 startCacheJob 返回前就发出 job-done。
  // 若等 invoke 返回后再设置 running，迟到的 Promise 会把已完成的任务重新标成运行中。
  job.running = {
    rootId: next.rootId,
    mode: next.mode,
    phase,
    ...(next.target ? { target: next.target } : {}),
  }
  if (!canMinimizeMode(next.mode)) job.minimized = false
  job.progress = zeroProgress(next.rootId, next.mode, phase)
  job.cancelling = false
  job.pauseBusy = false
  let retry = false
  try {
    await api.startCacheJob(next.rootId, next.mode, next.target ?? null)
  } catch (err) {
    // 后端可能已有任务在运行（状态不同步时）：同步后等待其完成事件再继续出队。
    const status = await api.getJobStatus().catch(() => null)
    if (status) {
      job.queue.unshift(next)
      job.running = status
      job.progress = {
        ...zeroProgress(status.rootId, status.mode, status.phase),
        paused: status.paused ?? false,
      }
      return
    }
    job.running = null
    job.progress = null
    retry = true
    toast.error(err)
  } finally {
    startInFlight = false
    if (!job.running && job.queue.length > 0) {
      if (retry) {
        window.setTimeout(() => {
          void pump()
        }, 80)
      } else {
        void pump()
      }
    }
  }
}

async function releaseListener(off: Unlisten): Promise<void> {
  try {
    // Tauri 的 UnlistenFn 声明返回 void，实际注销仍可能异步失败。
    await off()
  } catch (err) {
    console.error('Failed to unsubscribe from job event', err)
  }
}

export function initJob(): Promise<void> {
  return (initialization ??= subscribeJob(unlisteners))
}

async function subscribeJob(listeners: Unlisten[]): Promise<void> {
  // 每次初始化独占一组监听。失败或卸载后，迟到的注册只能释放自己。
  const active = () => listeners === unlisteners && job.initialized
  async function track(pending: Promise<Unlisten>): Promise<void> {
    const off = await pending
    if (listeners === unlisteners) listeners.push(off)
    else void releaseListener(off)
  }

  try {
    await Promise.all([
      api.onJobProgress((p) => {
        if (active()) handleProgress(p)
      }),
      api.onJobDone((d) => {
        if (active()) void handleDone(d)
      }),
      api.onLibraryChanged((p) => {
        if (active()) onLibraryChanged(p.rootId)
      }),
    ].map(track))
  } catch (err) {
    if (listeners === unlisteners) disposeJob()
    throw err
  }
  if (listeners !== unlisteners) return
  job.initialized = true

  const { progress, lastDone } = job
  try {
    const status = await api.getJobStatus()
    // 查询期间的进度和完成事件更新，不能用旧快照恢复已经结束的任务。
    if (!active() || job.progress !== progress || job.lastDone !== lastDone || startInFlight) return
    if (status) {
      job.running = status
      if (!canMinimizeMode(status.mode)) job.minimized = false
      job.progress = {
        ...zeroProgress(status.rootId, status.mode, status.phase),
        paused: status.paused ?? false,
      }
    } else {
      job.running = null
      job.progress = null
      job.cancelling = false
      job.pauseBusy = false
      await pump()
    }
  } catch (err) {
    console.error('Failed to read job status', err)
  }
}

export function disposeJob(): void {
  const listeners = unlisteners
  unlisteners = []
  initialization = null
  job.initialized = false
  for (const off of listeners) void releaseListener(off)
}

/**
 * 根目录被移除时，把它在本地队列中尚未开始的任务一并移除。
 */
export function dropQueuedJob(rootId: number): void {
  job.queue = job.queue.filter((q) => q.rootId !== rootId)
}

/**
 * 将维护任务加入本地队列并尽快开始。
 * 返回是否已加入队列（同一文件夹的增量任务正在运行或已排队时返回 false，
 * 但 rebuild 可以排队覆盖正在进行的增量任务）。
 * 自动补图等后台入队可传 `{ background: true }`，不重新打开已最小化的弹窗。
 */
export function enqueue(
  rootId: number,
  mode: CacheJobMode = 'update',
  target?: EmbeddingJobTarget | null,
  options?: { background?: boolean },
): boolean {
  if (!queueJob(job.queue, job.running, rootId, mode, target)) return false
  if (!options?.background) job.minimized = false
  void pump()
  return true
}

/** 把任务弹窗最小化为后台任务卡，继续使用主界面 */
export function minimizeJob(): void {
  if (job.running && canMinimizeMode(job.running.mode)) job.minimized = true
}

/** 从后台任务卡恢复任务弹窗 */
export function restoreJob(): void {
  if (job.running) job.minimized = false
}

export async function cancelJob(): Promise<void> {
  if (!job.running || job.cancelling) return
  job.cancelling = true
  try {
    const ok = await api.cancelCacheJob()
    if (!ok) job.cancelling = false
  } catch (err) {
    job.cancelling = false
    toast.error(err)
  }
}

export function isJobPaused(): boolean {
  return job.running?.paused === true || job.progress?.paused === true
}

export async function pauseJob(): Promise<void> {
  if (!job.running || job.pauseBusy || job.cancelling) return
  const running = job.running
  if (running.mode === 'ocr-clear' || running.mode === 'embed-clear') return
  job.pauseBusy = true
  try {
    const ok = await api.pauseCacheJob()
    if (!ok) {
      toast.info(t('job.pauseUnavailable'))
      return
    }
    if (job.running && job.running.rootId === running.rootId) {
      job.running = { ...job.running, paused: true }
    }
    if (job.progress) job.progress = { ...job.progress, paused: true }
    toast.info(t('job.pausedToast', { label: jobModeLabel(running.mode) }))
  } catch (err) {
    toast.error(err)
  } finally {
    job.pauseBusy = false
  }
}

export async function resumeJob(): Promise<void> {
  if (!job.running || job.pauseBusy) return
  const running = job.running
  job.pauseBusy = true
  try {
    const ok = await api.resumeCacheJob()
    if (!ok) {
      toast.info(t('job.pauseUnavailable'))
      return
    }
    if (job.running && job.running.rootId === running.rootId) {
      job.running = { ...job.running, paused: false }
    }
    if (job.progress) job.progress = { ...job.progress, paused: false }
    toast.info(t('job.resumedToast', { label: jobModeLabel(running.mode) }))
  } catch (err) {
    toast.error(err)
  } finally {
    job.pauseBusy = false
  }
}
