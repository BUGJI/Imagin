import type { CacheJobMode, RunningJob } from '../api/types'

export interface QueuedJob {
  rootId: number
  mode: CacheJobMode
}

function family(mode: CacheJobMode): CacheJobMode {
  if (mode === 'ocr-rebuild') return 'ocr'
  if (mode === 'rebuild') return 'update'
  return mode
}

/** Only merge equivalent work. Never downgrade a queued rebuild or move work across a clear. */
export function queueJob(
  queue: QueuedJob[],
  running: RunningJob | null,
  rootId: number,
  mode: CacheJobMode,
): boolean {
  const group = family(mode)
  const force = mode === 'rebuild' || mode === 'ocr-rebuild'
  for (let i = queue.length - 1; i >= 0; i--) {
    const entry = queue[i]
    if (entry.rootId !== rootId) continue
    if (family(entry.mode) !== group) break
    if (!force || entry.mode === mode) return false
    entry.mode = mode
    return true
  }
  if (!force && running?.rootId === rootId && family(running.mode) === group &&
      !queue.some((entry) => entry.rootId === rootId)) return false
  queue.push({ rootId, mode })
  return true
}
