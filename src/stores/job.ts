import { reactive } from 'vue'

import * as api from '../api/backend'
import type { CacheJobMode, JobDone, JobProgress, RunningJob } from '../api/types'
import { formatDuration } from '../utils/format'
import { flushLibraryChanges, onLibraryChanged } from './library'
import { toast } from './toast'

export interface QueuedJob {
  rootId: number
  mode: CacheJobMode
}

export const MODE_LABELS: Record<CacheJobMode, string> = {
  update: '更新索引',
  rebuild: '重建缓存',
  'scan-cache': '扫描缓存',
  clean: '清理缓存',
}

export const job = reactive({
  initialized: false,
  running: null as RunningJob | null,
  progress: null as JobProgress | null,
  queue: [] as QueuedJob[],
  cancelling: false,
  lastDone: null as JobDone | null,
})

let startInFlight = false
const unlisteners: Array<() => void> = []

function initialPhase(mode: CacheJobMode): string {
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
    thumbSkipped: 0,
    unchanged: 0,
    added: 0,
    updated: 0,
    removed: 0,
    cleanedThumbs: 0,
    scanErrors: 0,
    elapsedMs: 0,
  }
}

function handleProgress(p: JobProgress): void {
  // 同一时间后端只有一个任务；如果收到未知任务的事件，以事件为准更新状态。
  if (!job.running || job.running.rootId !== p.rootId) {
    job.running = { rootId: p.rootId, mode: p.mode, phase: p.phase }
  } else if (job.running.phase !== p.phase) {
    job.running = { ...job.running, phase: p.phase }
  }
  job.progress = p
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
  await flushLibraryChanges()
  if (job.running && job.running.rootId === d.rootId) {
    job.running = null
  }

  const label = MODE_LABELS[d.mode] ?? '缓存任务'
  if (d.error) {
    toast.error(`${label}失败 · ${d.error}`)
  } else if (d.cancelled) {
    const kept = d.succeeded > 0 ? ` · 保留 ${d.succeeded} 张缩略图` : ''
    const incomplete = !d.scanComplete ? ' · 扫描未完成，未清理缺失索引' : ''
    toast.info(`已取消 · ${label}${kept}${incomplete}`)
  } else {
    const parts: string[] = []
    if (d.added) parts.push(`新增索引 ${d.added}`)
    if (d.updated) parts.push(`更新索引 ${d.updated}`)
    if (d.removed) parts.push(`移除索引 ${d.removed}`)
    if (d.succeeded) {
      parts.push(d.mode === 'scan-cache' ? `复用缩略图 ${d.succeeded} 张` : `缩略图 ${d.succeeded} 张`)
    }
    if (d.failed) parts.push(`失败 ${d.failed} 张`)
    if (d.thumbSkipped) parts.push(`跳过压缩 ${d.thumbSkipped} 张`)
    if (d.cleanedThumbs) parts.push(`清理缩略图 ${d.cleanedThumbs}`)
    if (!d.scanComplete) parts.push('扫描不完整，已保留未访问索引')
    if (d.scanErrors) parts.push(`跳过异常路径 ${d.scanErrors} 处`)
    if (parts.length === 0) {
      toast.info(d.mode === 'scan-cache' ? '未发现可复用的缓存缩略图' : '索引已是最新')
    } else {
      let text = `${label}完成 · ${parts.join(' · ')} · ${formatDuration(d.elapsedMs)}`
      const sample = d.scanErrorSamples[0]
      if (d.scanErrors > 0 && sample) {
        text += ` · 例如 ${sample}`
      }
      if (d.failed > 0 || d.scanErrors > 0 || !d.scanComplete) toast.info(text)
      else toast.success(text)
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
  job.running = { rootId: next.rootId, mode: next.mode, phase }
  job.progress = zeroProgress(next.rootId, next.mode, phase)
  job.cancelling = false
  let retry = false
  try {
    await api.startCacheJob(next.rootId, next.mode)
  } catch (err) {
    // 后端可能已有任务在运行（状态不同步时）：同步后等待其完成事件再继续出队。
    const status = await api.getJobStatus().catch(() => null)
    if (status) {
      if (!job.queue.some((q) => q.rootId === next.rootId)) job.queue.unshift(next)
      job.running = status
      job.progress = zeroProgress(status.rootId, status.mode, status.phase)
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

export async function initJob(): Promise<void> {
  if (job.initialized) return
  job.initialized = true
  const [offProgress, offDone, offLibrary] = await Promise.all([
    api.onJobProgress(handleProgress),
    api.onJobDone((d) => {
      void handleDone(d)
    }),
    api.onLibraryChanged((p) => {
      void onLibraryChanged(p.rootId)
    }),
  ])
  unlisteners.push(offProgress, offDone, offLibrary)

  try {
    const status = await api.getJobStatus()
    if (status) {
      job.running = status
      job.progress = zeroProgress(status.rootId, status.mode, status.phase)
    } else {
      await pump()
    }
  } catch (err) {
    console.error('读取任务状态失败', err)
  }
}

export function disposeJob(): void {
  for (const off of unlisteners.splice(0)) off()
  job.initialized = false
}

/**
 * 根目录被移除时，把它在本地队列中尚未开始的任务一并移除。
 */
export function dropQueuedJob(rootId: number): void {
  const index = job.queue.findIndex((q) => q.rootId === rootId)
  if (index >= 0) job.queue.splice(index, 1)
}

/**
 * 将维护任务加入本地队列并尽快开始。
 * 返回是否已加入队列（同一文件夹的增量任务正在运行或已排队时返回 false，
 * 但 rebuild 可以排队覆盖正在进行的增量任务）。
 */
export function enqueue(rootId: number, mode: CacheJobMode = 'update'): boolean {
  const queued = job.queue.find((q) => q.rootId === rootId)
  if (queued) {
    queued.mode = mode
    return true
  }
  if (job.running && job.running.rootId === rootId && mode !== 'rebuild') return false
  job.queue.push({ rootId, mode })
  void pump()
  return true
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
