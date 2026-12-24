import { reactive, watch } from 'vue'

import * as api from '../api/backend'
import { autoCheckUpdates } from './preferences'
import { errorText, toast } from './toast'

export type UpdateStatus = 'idle' | 'checking' | 'update' | 'latest' | 'no-release' | 'error'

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
}

const DEFAULT_RELEASES_URL = 'https://github.com/BUGJI/Imagin/releases'
const LAST_CHECK_KEY = 'imagin.updateLastCheck'
/** 自动检查最小间隔：24 小时内启动多次不重复请求 GitHub API */
const AUTO_CHECK_INTERVAL_MS = 24 * 60 * 60 * 1000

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
})

let inflight: Promise<void> | null = null
let inflightManual = false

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

function isAutoCheckDue(now: number): boolean {
  const last = readLastCheck()
  return last === 0 || now < last || now - last >= AUTO_CHECK_INTERVAL_MS
}

interface CheckOptions {
  /** 手动检查不受“自动检查已关闭”和 24 小时节流限制 */
  manual?: boolean
}

export function checkForUpdates(options: CheckOptions = {}): Promise<void> {
  const manual = options.manual === true
  if (!manual && !autoCheckUpdates.value) return Promise.resolve()
  if (inflight) return inflight

  const run = async (): Promise<void> => {
    updateState.status = 'checking'
    updateState.error = null
    try {
      const result = await api.checkForUpdate()
      // 自动检查进行中用户关闭了自动更新：丢弃本次结果且不弹提示
      if (!manual && !autoCheckUpdates.value) {
        if (updateState.status === 'checking') updateState.status = 'idle'
        return
      }

      const checkedAt = Date.now()
      updateState.currentVersion = result.currentVersion
      updateState.latestVersion = result.latestVersion
      updateState.latestTag = result.latestTag
      updateState.releaseName = result.releaseName
      updateState.releaseUrl = result.releaseUrl || DEFAULT_RELEASES_URL
      updateState.publishedAt = result.publishedAt
      updateState.lastCheckedAt = checkedAt
      writeLastCheck(checkedAt)

      if (result.updateAvailable) {
        updateState.status = 'update'
        const version = result.latestVersion ?? result.latestTag ?? ''
        toast.info(`发现新版本 ${version.startsWith('v') ? '' : 'v'}${version}，可在「设置 → 关于」查看`)
      } else if (result.latestVersion) {
        updateState.status = 'latest'
        if (manual) toast.success('当前已是最新版本')
      } else {
        updateState.status = 'no-release'
        if (manual) toast.info('远端暂未发布 Release')
      }
    } catch (err) {
      if (!manual && !autoCheckUpdates.value) {
        if (updateState.status === 'checking') updateState.status = 'idle'
        return
      }
      const message = errorText(err)
      updateState.status = 'error'
      updateState.error = message
      if (manual) toast.error(`检查更新失败：${message}`)
      else console.error('自动检查更新失败', err)
    } finally {
      inflight = null
      inflightManual = false
    }
  }

  inflightManual = manual
  inflight = run()
  return inflight
}

/** 启动时调用：自动检查开启且距上次成功检查超过 24 小时（或从未检查）时检测远端 Release */
export function initUpdateChecker(): void {
  if (!autoCheckUpdates.value) return
  if (!isAutoCheckDue(Date.now())) return
  void checkForUpdates()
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
    if (isAutoCheckDue(Date.now())) void checkForUpdates()
    return
  }
  if (!inflightManual && updateState.status === 'checking') updateState.status = 'idle'
})
