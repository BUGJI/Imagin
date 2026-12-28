import { reactive, watch } from 'vue'
import { relaunch } from '@tauri-apps/plugin-process'
import { check as checkTauriUpdate, type Update } from '@tauri-apps/plugin-updater'

import * as api from '../api/backend'
import { t } from '../i18n'
import {
  isAutoUpdateCheckDue,
  updateCheckIntervalMs,
  updateTimerChunkMs,
} from '../utils/updatePolicy'
import { autoCheckUpdates, updateCheckInterval, updateMode } from './preferences'
import { errorText, toast } from './toast'

export type UpdateStatus =
  | 'idle'
  | 'checking'
  | 'update'
  | 'latest'
  | 'no-release'
  | 'error'
  | 'downloading'
  | 'installing'
  | 'installed'

/** 当前发现的更新通过哪种方式交付：应用内安装或打开发布页 */
export type UpdateSource = 'inApp' | 'release'

interface UpdateState {
  status: UpdateStatus
  currentVersion: string
  latestVersion: string | null
  latestTag: string | null
  releaseName: string | null
  releaseUrl: string
  publishedAt: string | null
  error: string | null
  lastCheckedAt: number | null
  /** 发现更新时的交付方式；无更新时为 null */
  source: UpdateSource | null
  /** 应用内更新不可用时回退到发布页的原因 */
  fallbackReason: string | null
  /** 最近一次应用内下载或安装失败的原因 */
  installError: string | null
  downloadedBytes: number
  totalBytes: number | null
}

const DEFAULT_RELEASES_URL = 'https://github.com/BUGJI/Imagin/releases'
const LAST_CHECK_KEY = 'imagin.updateLastCheck'
const IN_APP_CHECK_TIMEOUT_MS = 15_000
const IN_APP_DOWNLOAD_TIMEOUT_MS = 30 * 60 * 1000

export const updateState = reactive<UpdateState>({
  status: 'idle',
  currentVersion: '',
  latestVersion: null,
  latestTag: null,
  releaseName: null,
  releaseUrl: DEFAULT_RELEASES_URL,
  publishedAt: null,
  error: null,
  lastCheckedAt: null,
  source: null,
  fallbackReason: null,
  installError: null,
  downloadedBytes: 0,
  totalBytes: null,
})

let inflight: Promise<void> | null = null
let inflightManual = false
let autoTimer: number | null = null
let nextAutoCheckAt: number | null = null
let pendingUpdate: Update | null = null
/** 每次检查的令牌：更新方式切换或关闭自动检查时使旧请求结果失效 */
let checkToken = 0
let recheckAfterInflight = false

function readLastCheck(): number {
  try {
    const raw = Number(localStorage.getItem(LAST_CHECK_KEY))
    return Number.isFinite(raw) && raw > 0 ? raw : 0
  } catch {
    return 0
  }
}

function writeLastCheck(ms: number): void {
  try {
    localStorage.setItem(LAST_CHECK_KEY, String(ms))
  } catch {
    // localStorage 不可用时忽略，仅影响自动检查节流
  }
}

function normalizeVersion(raw: string): string {
  return raw.trim().replace(/^[vV]/, '')
}

function versionLabel(version: string | null, tag: string | null = null): string {
  const value = (version ?? tag ?? '').trim()
  if (!value) return ''
  return /^[vV]/.test(value) ? value : `v${value}`
}

function isInstallBusy(): boolean {
  return (
    updateState.status === 'downloading' ||
    updateState.status === 'installing' ||
    updateState.status === 'installed'
  )
}

function closePendingUpdate(): void {
  const update = pendingUpdate
  pendingUpdate = null
  if (update) void update.close().catch(() => undefined)
}

function resetDownloadProgress(): void {
  updateState.downloadedBytes = 0
  updateState.totalBytes = null
}

function clearRemoteInfo(): void {
  closePendingUpdate()
  updateState.latestVersion = null
  updateState.latestTag = null
  updateState.releaseName = null
  updateState.releaseUrl = DEFAULT_RELEASES_URL
  updateState.publishedAt = null
  updateState.source = null
  updateState.fallbackReason = null
  updateState.installError = null
  resetDownloadProgress()
}

function markChecked(checkedAt: number): void {
  updateState.lastCheckedAt = checkedAt
  writeLastCheck(checkedAt)
}

function applyReleaseResult(result: Awaited<ReturnType<typeof api.checkForUpdate>>): void {
  updateState.currentVersion = result.currentVersion
  updateState.latestVersion = result.latestVersion
  updateState.latestTag = result.latestTag
  updateState.releaseName = result.releaseName
  updateState.releaseUrl = result.releaseUrl || DEFAULT_RELEASES_URL
  updateState.publishedAt = result.publishedAt
}

function clearAutoTimer(): void {
  if (autoTimer !== null) {
    window.clearTimeout(autoTimer)
    autoTimer = null
  }
  nextAutoCheckAt = null
}

function armAutoTimerAt(targetAt: number): void {
  clearAutoTimer()
  if (!autoCheckUpdates.value) return
  if (updateCheckIntervalMs(updateCheckInterval.value) === null) return
  nextAutoCheckAt = targetAt
  const delay = Math.max(0, targetAt - Date.now())
  autoTimer = window.setTimeout(onAutoTimer, updateTimerChunkMs(delay))
}

function onAutoTimer(): void {
  autoTimer = null
  if (!autoCheckUpdates.value) {
    nextAutoCheckAt = null
    return
  }
  if (isInstallBusy()) return
  if (inflight) {
    // 定时器与手动检查重叠时，等当前请求结束后再短间隔重试，避免定时链丢失
    armAutoTimerAt(Date.now() + 60_000)
    return
  }
  const interval = updateCheckInterval.value
  if (updateCheckIntervalMs(interval) === null) {
    nextAutoCheckAt = null
    return
  }
  if (nextAutoCheckAt !== null && Date.now() < nextAutoCheckAt) {
    // 「每月」等长周期按 12 小时分段等待，尚未到目标时间时继续续接
    armAutoTimerAt(nextAutoCheckAt)
    return
  }
  if (!isAutoUpdateCheckDue(readLastCheck(), Date.now(), interval)) {
    const ms = updateCheckIntervalMs(interval)
    if (ms !== null) armAutoTimerAt(readLastCheck() + ms)
    return
  }
  void checkForUpdates()
}

/** 从当前时刻起等待一个完整周期后再次自动检查 */
function scheduleNextAutoCheck(): void {
  clearAutoTimer()
  if (!autoCheckUpdates.value) return
  const ms = updateCheckIntervalMs(updateCheckInterval.value)
  if (ms === null) return
  armAutoTimerAt(Date.now() + ms)
}

/**
 * 按当前设置决定立即自动检查（已到期或从未检查）或等待剩余时间。
 * checkStartup=false 用于运行中切换设置：仅启动时模式不立刻补查。
 */
function maybeAutoCheckNow(options: { checkStartup?: boolean } = {}): void {
  clearAutoTimer()
  if (!autoCheckUpdates.value) return
  const interval = updateCheckInterval.value
  const ms = updateCheckIntervalMs(interval)
  if (ms === null) {
    if (options.checkStartup !== false) void checkForUpdates()
    return
  }
  const last = readLastCheck()
  const now = Date.now()
  if (isAutoUpdateCheckDue(last, now, interval)) {
    void checkForUpdates()
    return
  }
  armAutoTimerAt(last + ms)
}

async function checkReleaseMode(
  manual: boolean,
  token: number,
  fallbackReason: string | null = null,
): Promise<boolean> {
  try {
    const result = await api.checkForUpdate()
    if (token !== checkToken) return false

    applyReleaseResult(result)
    markChecked(Date.now())

    if (result.updateAvailable) {
      updateState.status = 'update'
      updateState.source = 'release'
      updateState.fallbackReason = fallbackReason
      const label = versionLabel(result.latestVersion, result.latestTag)
      const fallbackNote = fallbackReason ? t('update.toasts.fallbackSuffix') : ''
      toast.info(t('update.toasts.foundRelease', { version: label, fallback: fallbackNote }))
    } else if (result.latestVersion) {
      updateState.status = 'latest'
      if (manual) toast.success(t('update.toasts.latest'))
    } else {
      updateState.status = 'no-release'
      if (manual) toast.info(t('update.toasts.noRelease'))
    }
    return true
  } catch (err) {
    if (token !== checkToken) return false
    const message = fallbackReason
      ? t('update.toasts.inAppUnavailableFallback', {
          reason: fallbackReason,
          error: errorText(err),
        })
      : errorText(err)
    updateState.status = 'error'
    updateState.error = message
    if (manual) toast.error(t('update.toasts.checkFailed', { message }))
    else console.error('Automatic update check failed:', message)
    return false
  }
}

async function checkInAppMode(manual: boolean, token: number): Promise<boolean> {
  try {
    const update = await checkTauriUpdate({ timeout: IN_APP_CHECK_TIMEOUT_MS })
    if (token !== checkToken) {
      if (update) void update.close().catch(() => undefined)
      return false
    }

    markChecked(Date.now())
    if (!update) {
      updateState.status = 'latest'
      if (manual) toast.success(t('update.toasts.latest'))
      return true
    }

    pendingUpdate = update
    const version = normalizeVersion(update.version)
    const tag = `v${version}`
    updateState.currentVersion = update.currentVersion || updateState.currentVersion
    updateState.latestVersion = version
    updateState.latestTag = tag
    updateState.releaseName = null
    updateState.publishedAt = update.date ?? null
    updateState.releaseUrl = `${DEFAULT_RELEASES_URL}/tag/${encodeURIComponent(tag)}`
    updateState.source = 'inApp'
    updateState.status = 'update'
    toast.info(t('update.toasts.foundInApp', { version: versionLabel(version) }))
    return true
  } catch (err) {
    if (token !== checkToken) return false
    // 尚无签名更新清单、网络不通或更新插件不可用时，回退到 GitHub Release 检测与发布页
    return checkReleaseMode(manual, token, errorText(err))
  }
}

interface CheckOptions {
  /** 手动检查不受“自动检查已关闭”和检查周期限制 */
  manual?: boolean
}

export function checkForUpdates(options: CheckOptions = {}): Promise<void> {
  const manual = options.manual === true
  if (!manual && !autoCheckUpdates.value) return Promise.resolve()
  if (isInstallBusy()) return Promise.resolve()
  if (inflight) return inflight

  const mode = updateMode.value
  const token = ++checkToken
  const run = async (): Promise<void> => {
    closePendingUpdate()
    clearRemoteInfo()
    updateState.status = 'checking'
    updateState.error = null

    let succeeded = false
    try {
      succeeded =
        mode === 'inApp'
          ? await checkInAppMode(manual, token)
          : await checkReleaseMode(manual, token)
    } finally {
      inflight = null
      inflightManual = false
      if (token !== checkToken) {
        if (recheckAfterInflight) {
          recheckAfterInflight = false
          void checkForUpdates()
        }
      } else if (!autoCheckUpdates.value) {
        clearAutoTimer()
      } else if (!manual || succeeded) {
        scheduleNextAutoCheck()
      }
    }
  }

  inflightManual = manual
  inflight = run()
  return inflight
}

/** 下载并安装当前发现的应用内更新；失败时保留更新信息并允许回退到发布页 */
export async function installUpdate(): Promise<void> {
  const update = pendingUpdate
  if (!update) return
  if (updateState.status === 'downloading' || updateState.status === 'installing') return

  updateState.status = 'downloading'
  updateState.installError = null
  updateState.fallbackReason = null
  resetDownloadProgress()

  try {
    await update.downloadAndInstall(
      (event) => {
        if (event.event === 'Started') {
          updateState.totalBytes = event.data.contentLength ?? null
          updateState.status = 'downloading'
        } else if (event.event === 'Progress') {
          updateState.downloadedBytes += event.data.chunkLength
        } else {
          updateState.status = 'installing'
        }
      },
      { timeout: IN_APP_DOWNLOAD_TIMEOUT_MS },
    )
    if (pendingUpdate === update) closePendingUpdate()
    if (updateState.totalBytes !== null) {
      updateState.downloadedBytes = updateState.totalBytes
    }
    updateState.status = 'installed'
    updateState.installError = null
    toast.success(t('update.toasts.installed'))
  } catch (err) {
    const message = errorText(err)
    updateState.status = 'update'
    updateState.installError = message
    toast.error(t('update.toasts.installFailed', { message }))
    if (autoCheckUpdates.value) scheduleNextAutoCheck()
  }
}

/** 重启应用以完成应用内更新 */
export async function restartToUpdate(): Promise<void> {
  try {
    await relaunch()
  } catch (err) {
    toast.error(t('update.toasts.restartFailed', { error: errorText(err) }))
  }
}

/** 启动时调用：按「自动检查更新」「检测时机」安排首次检查与周期检查 */
export function initUpdateChecker(): void {
  if (!autoCheckUpdates.value) return
  maybeAutoCheckNow({ checkStartup: true })
}

export async function openReleasePage(): Promise<void> {
  try {
    await api.openReleaseUrl(updateState.releaseUrl || DEFAULT_RELEASES_URL)
  } catch (err) {
    toast.error(err)
  }
}

watch(autoCheckUpdates, (enabled) => {
  if (enabled) {
    maybeAutoCheckNow({ checkStartup: true })
    return
  }
  clearAutoTimer()
  if (inflight && !inflightManual) {
    checkToken++
    recheckAfterInflight = false
    if (updateState.status === 'checking') updateState.status = 'idle'
  }
})

watch(updateCheckInterval, () => {
  if (!autoCheckUpdates.value || isInstallBusy()) return
  maybeAutoCheckNow({ checkStartup: false })
})

watch(updateMode, () => {
  if (isInstallBusy()) return
  // 使切换前尚未返回的检查结果失效
  checkToken++
  clearRemoteInfo()
  updateState.status = 'idle'
  updateState.error = null
  if (inflight) {
    recheckAfterInflight = true
    return
  }
  // 切换更新方式后立即按新方式重新检查（自动检查关闭时不主动联网）
  void checkForUpdates()
})
