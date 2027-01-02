import { computed, watch } from 'vue'

import {
  COLUMN_BASE_WIDTH,
  DEFAULT_ZOOM,
  DEFAULT_ZOOM_MAX,
  ZOOM_MAX_MAX,
  ZOOM_MAX_MIN,
  ZOOM_MIN,
  type SettingKey,
  type SettingValue,
} from '../types/settings'
import { flushSetting, resetSetting, useSetting } from './settings'

export {
  COLUMN_BASE_WIDTH,
  DEFAULT_ZOOM,
  DEFAULT_ZOOM_MAX,
  ZOOM_MAX_MAX,
  ZOOM_MAX_MIN,
  ZOOM_MIN,
}

export type ViewMode = SettingValue<'viewMode'>
/** 卡片上的可选显示项：不显示 / 悬停显示 / 一直显示 */
export type DisplayMode = SettingValue<'cardFavMode'>
/** 灯箱滚轮行为：缩放图片 / 切换上一张下一张 */
export type WheelAction = SettingValue<'lightboxWheelAction'>

/**
 * 界面偏好设置：统一通过 useSetting 持久化到后端 settings 表
 * （键名沿用旧版 localStorage 的后缀：viewMode / cardNameMode / lightboxWheelAction 等）。
 */
export const viewMode = useSetting('viewMode')
export const rememberZoom = useSetting('rememberZoom')
export const zoomMax = useSetting('zoomMax')
/** 卡片缩放：值越大卡片越小，一行容纳更多（列宽目标 = 200 / zoom）；仅开启“记忆缩放”时写回 */
export const itemZoom = useSetting('itemZoom', { shouldPersist: () => rememberZoom.value })
export const cardNameMode = useSetting('cardNameMode')
export const cardExtMode = useSetting('cardExtMode')
export const favoriteButtonMode = useSetting('cardFavMode')
/** 搜索命中信息浮层的显示方式：不显示 / 悬停显示 / 一直显示 */
export const cardMatchMode = useSetting('cardMatchMode')
/** AI 语义搜索结果相似度分数的显示方式：不显示 / 悬停显示 / 一直显示 */
export const cardScoreMode = useSetting('cardScoreMode')
export const animationsEnabled = useSetting('animationsEnabled')
export const disableBlur = useSetting('disableBlur')
export const nativeTitlebar = useSetting('nativeTitlebar')
/** 关闭主窗口时的行为：询问 / 直接关闭 / 最小化到托盘 */
export type CloseBehavior = SettingValue<'closeBehavior'>
export const closeBehavior = useSetting('closeBehavior')
/** 记住窗口大小、位置与最大化状态，下次启动时恢复 */
export const rememberWindowState = useSetting('rememberWindowState')
export const sidebarCollapsed = useSetting('sidebarCollapsed')
export const favoritesEnabled = useSetting('favoritesEnabled')
/** 停用收藏时隐藏卡片星标和快捷键，保留用户设定的显示方式。 */
export const effectiveFavoriteButtonMode = computed(() =>
  favoritesEnabled.value ? favoriteButtonMode.value : 'none',
)
export const tagsEnabled = useSetting('tagsEnabled')
export const wheelAction = useSetting('lightboxWheelAction')
/** 灯箱 Ctrl+C 复制行为：复制原文件 / 复制图片内容（位图） */
export type LightboxCopyAction = SettingValue<'lightboxCopyAction'>
export const lightboxCopyAction = useSetting('lightboxCopyAction')

// ---------- 开发者选项中的可调策略 ----------
export const devOptions = useSetting('devOptions')
export const embeddingVerificationTools = useSetting('embeddingVerificationTools')
export const lightboxZoomMin = useSetting('lightboxZoomMin')
export const lightboxZoomMax = useSetting('lightboxZoomMax')
export const lightboxZoomStep = useSetting('lightboxZoomStep')
export const imageBufferLazy = useSetting('imageBufferLazy')
export const imagePreload = useSetting('imagePreload')
export const imageTallCap = useSetting('imageTallCap')
export const lightboxPreloadRadius = useSetting('lightboxPreloadRadius', { debounce: 0 })
export const lightboxDeferPreload = useSetting('lightboxDeferPreload')
export const thumbFilter = useSetting('thumbFilter')
export const thumbSkipMaxBytes = useSetting('thumbSkipMaxBytes')
export const scanExcludeHidden = useSetting('scanExcludeHidden')
export const embeddingMemoryMiB = useSetting('embeddingMemoryMiB')
export const embeddingConcurrency = useSetting('embeddingConcurrency')
export const semanticTopK = useSetting('semanticTopK')
export const rerankTopK = useSetting('rerankTopK')
export const embeddingQueryCacheSize = useSetting('embeddingQueryCacheSize')
/** 启动时及按设定时机自动检测远端 Release 是否有新版本 */
export const autoCheckUpdates = useSetting('autoCheckUpdates')
/** 自动检查时机：仅启动时或固定时间间隔 */
export type UpdateCheckInterval = SettingValue<'updateCheckInterval'>
export const updateCheckInterval = useSetting('updateCheckInterval')
/** 更新方式：跳转发布页 / 应用内下载安装 */
export type UpdateMode = SettingValue<'updateMode'>
export const updateMode = useSetting('updateMode')

/** 开发者选项页内的可调策略（关闭开发者选项时全部恢复默认值） */
export const DEV_OPTION_KEYS = [
  'imageBufferLazy',
  'imagePreload',
  'thumbFilter',
  'thumbSkipMaxBytes',
  'embeddingMemoryMiB',
  'semanticTopK',
  'rerankTopK',
  'embeddingQueryCacheSize',
  'embeddingVerificationTools',
] as const satisfies readonly SettingKey[]

// 关闭开发者选项时把内部策略恢复默认，避免高级参数在关闭后残留
watch(devOptions, (enabled) => {
  if (enabled) return
  void Promise.all(DEV_OPTION_KEYS.map((key) => resetSetting(key)))
})

function roundZoom(value: number): number {
  return Math.round(value * 10) / 10
}

// zoomMax 收敛在 [1, 8]，调小时同步收敛当前卡片缩放
watch(zoomMax, (value) => {
  const clamped = Math.min(
    ZOOM_MAX_MAX,
    Math.max(ZOOM_MAX_MIN, Number.isFinite(value) ? value : DEFAULT_ZOOM_MAX),
  )
  if (clamped !== value) {
    zoomMax.value = clamped
    return
  }
  if (itemZoom.value > clamped) itemZoom.value = clamped
})

// 卡片缩放限制在 [0.5, zoomMax]，保留一位小数
watch(itemZoom, (value) => {
  const clamped = roundZoom(Math.min(zoomMax.value, Math.max(ZOOM_MIN, value)))
  if (clamped !== value) itemZoom.value = clamped
})

// 开启“记忆缩放”时立即把当前缩放值写回（关闭时不再跟随保存）
watch(rememberZoom, (value) => {
  if (value) void flushSetting('itemZoom')
})

// 灯箱缩放上下限保持 min <= max：修改一侧越界时自动收敛另一侧
watch(lightboxZoomMin, (min) => {
  if (lightboxZoomMax.value < min) lightboxZoomMax.value = min
})
watch(lightboxZoomMax, (max) => {
  if (lightboxZoomMin.value > max) lightboxZoomMin.value = max
})

export function applyAnimationPreference(): void {
  document.documentElement.classList.toggle('no-anim', !animationsEnabled.value)
}

watch(animationsEnabled, () => applyAnimationPreference())

export function applyBlurPreference(): void {
  document.documentElement.classList.toggle('no-blur', disableBlur.value)
}

watch(disableBlur, () => applyBlurPreference())
