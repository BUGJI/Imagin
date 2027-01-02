import type { CacheJobMode, EmbeddingJobTarget, RunningJob } from '../api/types'

export interface QueuedJob {
  rootId: number
  mode: CacheJobMode
  /** 语义嵌入任务入队时绑定的不可变目标（不携带密钥）。 */
  target?: EmbeddingJobTarget | null
}

function isEmbedMode(mode: CacheJobMode): boolean {
  return mode.startsWith('embed-') || mode === 'embed'
}

function family(mode: CacheJobMode): CacheJobMode {
  if (mode === 'ocr-rebuild') return 'ocr'
  if (mode === 'rebuild') return 'update'
  return mode
}

function targetKey(target?: EmbeddingJobTarget | null): string {
  if (!target) return ''
  return [
    target.profileId ?? '',
    target.revision ?? '',
    target.imageKey,
    target.trigger ?? '',
    target.updateId ?? '',
    target.rel ?? '',
  ].join('|')
}

function isEmbeddingBarrier(mode: CacheJobMode): boolean {
  return mode === 'embed-clear' || mode === 'embed-rebuild'
}

/**
 * Only merge equivalent work. Never downgrade a queued rebuild or move work across a clear.
 * Embedding jobs merge only identical operation + immutable target; clear/rebuild are barriers.
 */
export function queueJob(
  queue: QueuedJob[],
  running: RunningJob | null,
  rootId: number,
  mode: CacheJobMode,
  target?: EmbeddingJobTarget | null,
): boolean {
  if (isEmbedMode(mode)) {
    const ctx = targetKey(target)
    let barrierQueued = false
    for (let i = queue.length - 1; i >= 0; i--) {
      const entry = queue[i]
      if (entry.rootId !== rootId) continue
      if (entry.mode === mode && targetKey(entry.target) === ctx) return false
      if (isEmbeddingBarrier(entry.mode)) {
        barrierQueued = true
        break
      }
    }
    if (
      !barrierQueued &&
      running?.rootId === rootId &&
      running.mode === mode &&
      targetKey(running.target) === ctx
    ) {
      return false
    }
    queue.push({ rootId, mode, target: target ?? null })
    return true
  }
  const group = family(mode)
  const force = mode === 'rebuild' || mode === 'ocr-rebuild'
  for (let i = queue.length - 1; i >= 0; i--) {
    const entry = queue[i]
    if (entry.rootId !== rootId) continue
    if (isEmbedMode(entry.mode)) break
    if (family(entry.mode) !== group) break
    if (!force || entry.mode === mode) return false
    entry.mode = mode
    return true
  }
  if (
    !force &&
    running?.rootId === rootId &&
    family(running.mode) === group &&
    !queue.some((entry) => entry.rootId === rootId && !isEmbedMode(entry.mode))
  ) {
    return false
  }
  queue.push({ rootId, mode })
  return true
}
