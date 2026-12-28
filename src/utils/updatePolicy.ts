import type { SettingValue } from '../types/settings'

export type UpdateMode = SettingValue<'updateMode'>
export type UpdateCheckInterval = SettingValue<'updateCheckInterval'>

const HOUR_MS = 60 * 60 * 1000
const DAY_MS = 24 * HOUR_MS

/**
 * setTimeout 使用 32 位有符号整数保存延时，超过约 24.8 天会溢出并立即触发。
 * 「每月」的等待时间超过该上限，因此定时器按 12 小时分段续接。
 */
export const MAX_UPDATE_CHECK_TIMER_MS = 12 * HOUR_MS

export const UPDATE_MODE_OPTIONS = [
  { value: 'release', label: '跳转发布页' },
  { value: 'inApp', label: '应用内更新' },
] as const satisfies readonly { value: UpdateMode; label: string }[]

export const UPDATE_CHECK_INTERVAL_OPTIONS = [
  { value: 'startup', label: '仅启动时', ms: null },
  { value: 'hourly', label: '每小时', ms: HOUR_MS },
  { value: 'every3h', label: '每 3 小时', ms: 3 * HOUR_MS },
  { value: 'every6h', label: '每 6 小时', ms: 6 * HOUR_MS },
  { value: 'every12h', label: '每 12 小时', ms: 12 * HOUR_MS },
  { value: 'daily', label: '每天', ms: DAY_MS },
  { value: 'weekly', label: '每周', ms: 7 * DAY_MS },
  { value: 'monthly', label: '每月', ms: 30 * DAY_MS },
] as const satisfies readonly {
  value: UpdateCheckInterval
  label: string
  ms: number | null
}[]

/** 自动检查周期（毫秒）；「仅启动时」没有周期，返回 null */
export function updateCheckIntervalMs(interval: UpdateCheckInterval): number | null {
  const option = UPDATE_CHECK_INTERVAL_OPTIONS.find((item) => item.value === interval)
  return option ? option.ms : null
}

/**
 * 是否应在启动 / 重新排程时立即检查：
 * - 仅启动时：启动阶段视为到期（由调用方决定是否立刻检查）
 * - 定时周期：从未成功检查、系统时间回拨或已超过周期时到期
 */
export function isAutoUpdateCheckDue(
  lastCheckedAt: number,
  now: number,
  interval: UpdateCheckInterval,
): boolean {
  const ms = updateCheckIntervalMs(interval)
  if (ms === null) return true
  if (!Number.isFinite(lastCheckedAt) || lastCheckedAt <= 0) return true
  if (!Number.isFinite(now) || now <= lastCheckedAt) return true
  return now - lastCheckedAt >= ms
}

/** 距离下一次定时检查的等待时间（毫秒）；仅启动时返回 null */
export function autoUpdateCheckDelay(
  lastCheckedAt: number,
  now: number,
  interval: UpdateCheckInterval,
): number | null {
  const ms = updateCheckIntervalMs(interval)
  if (ms === null) return null
  if (isAutoUpdateCheckDue(lastCheckedAt, now, interval)) return 0
  return Math.max(0, ms - (now - lastCheckedAt))
}

/** 单次 setTimeout 的等待上限，避免超过 32 位整数范围 */
export function updateTimerChunkMs(delayMs: number): number {
  if (!Number.isFinite(delayMs) || delayMs <= 0) return 0
  return Math.min(delayMs, MAX_UPDATE_CHECK_TIMER_MS)
}
