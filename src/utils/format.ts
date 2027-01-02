import { t } from '../i18n'

/** 为界面数字添加千分位，非有限数显示为占位符 */
export function formatCount(value: number): string {
  return Number.isFinite(value) ? Math.round(value).toLocaleString('en-US') : '-'
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '-'
  if (bytes < 1024) return `${Math.round(bytes)} B`
  const units = ['KB', 'MB', 'GB', 'TB']
  let value = bytes / 1024
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit++
  }
  const text = value >= 100 ? value.toFixed(0) : value >= 10 ? value.toFixed(1) : value.toFixed(2)
  return `${text} ${units[unit]}`
}

export function formatDate(ms: number): string {
  if (!ms) return '-'
  const d = new Date(ms)
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`
}

export function formatDuration(ms: number): string {
  if (ms < 1000) return `${Math.max(0, Math.round(ms))} ms`
  const seconds = ms / 1000
  if (seconds < 60) {
    const rounded = Math.round(seconds * 10) / 10
    if (rounded < 60) return t('duration.seconds', { seconds: rounded.toFixed(1) })
    return t('duration.minutes', { minutes: 1, seconds: 0 })
  }
  let minutes = Math.floor(seconds / 60)
  let rest = Math.round(seconds % 60)
  if (rest === 60) {
    minutes += 1
    rest = 0
  }
  return t('duration.minutes', { minutes, seconds: rest })
}
