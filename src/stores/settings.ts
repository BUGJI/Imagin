import { computed, ref, type Ref, type WritableComputedRef } from 'vue'

import * as api from '../api/backend'
import { t } from '../i18n'
import {
  COLUMN_BASE_WIDTH,
  SETTINGS,
  ZOOM_MIN,
  type SettingKey,
  type SettingType,
  type SettingValue,
} from '../types/settings'
import { errorText, toast } from './toast'

/**
 * 统一的设置读写层（参照 image_browser 的 useSetting 设计，键名保持 Imagin 现有命名）。
 *
 * 设置持久化在后端 SQLite settings 表（key-value，值统一存字符串），
 * schema 定义在 types/settings.ts，包含默认值 / 类型 / 取值域 / 校验。
 * useSetting(key) 返回可直接 v-model 的响应式设置值，自动完成读取、变更写回与防抖合并。
 * 首次启动时会把旧版 localStorage（imagin.*）中的设置迁移到后端，随后清理旧键。
 */

interface InternalSpec {
  type: SettingType
  default: unknown
  values?: readonly string[]
  min?: number
  max?: number
  precision?: number
  normalize?: (value: unknown) => unknown
}

export interface UseSettingOptions<K extends SettingKey> {
  /** 覆盖 schema 默认值（例如主题按系统配色取默认值） */
  default?: SettingValue<K>
  values?: readonly string[]
  min?: number
  max?: number
  precision?: number
  normalize?: (value: SettingValue<K>) => SettingValue<K>
  /** 保存成功后不弹“已保存”提示（默认 true，保持静默） */
  silent?: boolean
  /** 返回 false 时只更新内存、不写回（例如未开启“记忆缩放”时的 itemZoom） */
  shouldPersist?: () => boolean
  /** 文本 / 数字输入连续变化时的写回防抖（ms），不传则按类型决定 */
  debounce?: number
  /** 保存成功后的回调；传入后不再弹默认提示 */
  onSaved?: (value: SettingValue<K>) => void
  /** 非静默模式下的成功提示文案 */
  message?: string
}

interface RuntimeOptions {
  silent: boolean
  debounce: number
  shouldPersist?: () => boolean
  onSaved?: (value: unknown) => void
  message?: string
}

interface PendingWrite {
  timer: number
  value: unknown
}

const LEGACY_PREFIX = 'imagin.'

/** 已注册的 spec（含页面 / store 传入的覆盖项） */
const specs = new Map<SettingKey, InternalSpec>()
/** 每个 key 共享的唯一响应式值，所有调用方看到同一份数据 */
const refs = new Map<SettingKey, Ref<unknown>>()
/** 每个 key 最近一次调用传入的运行时选项 */
const runtime = new Map<SettingKey, RuntimeOptions>()
const pending = new Map<SettingKey, PendingWrite>()

let initPromise: Promise<void> | null = null

function specFor(key: SettingKey): InternalSpec {
  const registered = specs.get(key)
  if (registered) return registered
  const base = SETTINGS[key] as unknown as InternalSpec
  specs.set(key, base)
  return base
}

function clampNumber(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value))
}

function roundTo(value: number, precision: number): number {
  return Number(value.toFixed(precision))
}

function decode(spec: InternalSpec, raw: unknown): unknown {
  if (raw == null) raw = spec.default
  let value: unknown
  switch (spec.type) {
    case 'bool':
      value = raw === true || raw === 'true'
      break
    case 'number': {
      const n = Number(raw)
      if (!Number.isFinite(n)) value = spec.default
      else if (spec.precision != null) value = roundTo(n, spec.precision)
      else value = n
      break
    }
    case 'json':
      try {
        value = typeof raw === 'string' ? JSON.parse(raw) : raw
      } catch {
        value = spec.default
      }
      break
    default: {
      value = raw == null ? spec.default : String(raw)
      if (spec.values && !spec.values.includes(value as string)) value = spec.default
    }
  }
  if (spec.min != null || spec.max != null) {
    const min = spec.min ?? -Infinity
    const max = spec.max ?? Infinity
    if (typeof value === 'number' && Number.isFinite(value)) {
      value = Math.min(max, Math.max(min, value))
    }
  }
  return spec.normalize ? spec.normalize(value) : value
}

function encode(spec: InternalSpec, value: unknown): string {
  if (spec.type === 'bool') return value ? 'true' : 'false'
  if (spec.type === 'json') return JSON.stringify(value)
  return String(value)
}

// ---------- 旧版 localStorage 迁移 ----------

/** 读取旧版 localStorage 中的设置并转换成新版值的字符串形式 */
function legacyRawFor(key: SettingKey): string | null {
  try {
    const raw = localStorage.getItem(LEGACY_PREFIX + key)
    if (raw === null) return null
    const spec = SETTINGS[key]
    if (spec.type === 'bool') return raw === '1' || raw === 'true' ? 'true' : 'false'
    if (key === 'theme' && raw === 'amoled') return 'black'
    return raw
  } catch {
    return null
  }
}

function legacyItemZoomRaw(): string | null {
  try {
    const saved = Number(localStorage.getItem(LEGACY_PREFIX + 'itemZoom'))
    if (Number.isFinite(saved) && saved > 0) return String(saved)
    // 兼容更早版本以像素保存的列宽：换算为等效缩放值
    const legacyWidth = Number(localStorage.getItem(LEGACY_PREFIX + 'columnWidth'))
    if (Number.isFinite(legacyWidth) && legacyWidth > 0) {
      return String(COLUMN_BASE_WIDTH / legacyWidth)
    }
  } catch {
    /* localStorage 不可用时忽略 */
  }
  return null
}

function cleanupLegacyKeys(): void {
  try {
    for (const key of Object.keys(SETTINGS)) {
      localStorage.removeItem(LEGACY_PREFIX + key)
    }
    localStorage.removeItem(LEGACY_PREFIX + 'columnWidth')
  } catch {
    /* ignore */
  }
}

/** 首次创建 ref 时（后端尚未载入）用旧版 localStorage 或默认值作为初始值 */
function initialValue(key: SettingKey, spec: InternalSpec): unknown {
  if (key === 'itemZoom') {
    const rememberSpec = specFor('rememberZoom')
    const remember = decode(
      rememberSpec,
      legacyRawFor('rememberZoom') ?? rememberSpec.default,
    ) as boolean
    if (!remember) return decode(spec, spec.default)
    const maxSpec = specFor('zoomMax')
    const max = decode(maxSpec, legacyRawFor('zoomMax') ?? maxSpec.default) as number
    const raw = legacyItemZoomRaw()
    const zoom = raw === null ? (decode(spec, spec.default) as number) : (decode(spec, raw) as number)
    return roundTo(clampNumber(zoom, ZOOM_MIN, max), 1)
  }
  const raw = legacyRawFor(key)
  return decode(spec, raw ?? spec.default)
}

function ensureRef(key: SettingKey, spec: InternalSpec): Ref<unknown> {
  const existing = refs.get(key)
  if (existing) return existing
  const entry = ref<unknown>(initialValue(key, spec))
  refs.set(key, entry)
  return entry
}

// ---------- 持久化 ----------

function cancelPending(key: SettingKey): void {
  const write = pending.get(key)
  if (write) {
    window.clearTimeout(write.timer)
    pending.delete(key)
  }
}

async function persist(key: SettingKey, value: unknown): Promise<boolean> {
  const spec = specFor(key)
  const opts = runtime.get(key) ?? { silent: true, debounce: 0 }
  try {
    await api.setSetting(key, encode(spec, value))
    if (opts.onSaved) opts.onSaved(value)
    else if (!opts.silent) toast.success(opts.message || t('settings.saved'))
    return true
  } catch (err) {
    console.error(`Failed to save setting ${key}`, err)
    toast.error(t('settings.saveFailed', { detail: errorText(err) }))
    return false
  }
}

function saveValue(key: SettingKey, raw: unknown): void {
  const spec = specFor(key)
  const next = decode(spec, raw)
  const entry = ensureRef(key, spec)
  entry.value = next

  const opts = runtime.get(key) ?? { silent: true, debounce: 0 }
  if (opts.shouldPersist && !opts.shouldPersist()) {
    cancelPending(key)
    return
  }
  if (opts.debounce > 0) {
    cancelPending(key)
    const timer = window.setTimeout(() => {
      pending.delete(key)
      void persist(key, entry.value)
    }, opts.debounce)
    pending.set(key, { timer, value: next })
  } else {
    cancelPending(key)
    void persist(key, next)
  }
}

/**
 * 读取 / 修改单个设置：返回可 v-model 的响应式值。
 * 所有模块级 store 直接调用即可（首次读取由 initSettings 统一载入，无需生命周期钩子）。
 */
export function useSetting<K extends SettingKey>(
  key: K,
  options: UseSettingOptions<K> = {},
): WritableComputedRef<SettingValue<K>> {
  const base = SETTINGS[key] as unknown as InternalSpec
  let spec = specs.get(key)
  if (!spec) {
    spec = {
      type: base.type,
      default: options.default !== undefined ? options.default : base.default,
      values: options.values ?? base.values,
      min: options.min ?? base.min,
      max: options.max ?? base.max,
      precision: options.precision ?? base.precision,
      normalize:
        (options.normalize as ((value: unknown) => unknown) | undefined) ?? base.normalize,
    }
    specs.set(key, spec)
  }

  const debounce =
    options.debounce ?? (spec.type === 'number' || spec.type === 'string' ? 400 : 0)
  runtime.set(key, {
    silent: options.silent ?? true,
    debounce,
    shouldPersist: options.shouldPersist,
    onSaved: options.onSaved as ((value: unknown) => void) | undefined,
    message: options.message,
  })

  const entry = ensureRef(key, spec)
  return computed<SettingValue<K>>({
    get: () => entry.value as SettingValue<K>,
    set: (value) => saveValue(key, value),
  })
}

/** 立即写回某个设置的当前值（跳过防抖，等待写入完成） */
export async function flushSetting(key: SettingKey): Promise<boolean> {
  cancelPending(key)
  const spec = specFor(key)
  return persist(key, ensureRef(key, spec).value)
}

/** 立即更新并写入某个设置的指定值（跳过防抖，等待写入完成） */
export async function setSettingValue<K extends SettingKey>(
  key: K,
  value: SettingValue<K>,
): Promise<boolean> {
  cancelPending(key)
  const spec = specFor(key)
  const next = decode(spec, value)
  ensureRef(key, spec).value = next
  return persist(key, next)
}

/** 将单个设置恢复为默认值：立即更新内存并写回后端 */
export async function resetSetting(key: SettingKey): Promise<boolean> {
  const spec = specFor(key)
  cancelPending(key)
  const next = decode(spec, spec.default)
  ensureRef(key, spec).value = next
  return persist(key, next)
}

/** 批量恢复默认值，全部成功后给出一次提示 */
export async function resetSettings(keys: readonly SettingKey[]): Promise<void> {
  const results = await Promise.all(keys.map((key) => resetSetting(key)))
  if (results.every(Boolean)) toast.success(t('settings.restored'))
}

// ---------- 启动载入与迁移 ----------

function hasOwn(map: Record<string, string>, key: string): boolean {
  return Object.prototype.hasOwnProperty.call(map, key)
}

async function loadSettings(): Promise<void> {
  let stored: Record<string, string> = {}
  let backendOk = true
  try {
    stored = await api.getSettings()
  } catch (err) {
    backendOk = false
    console.error('Failed to read settings; using local defaults', err)
  }

  const keys = Object.keys(SETTINGS) as SettingKey[]
  const resolved = new Map<SettingKey, unknown>()
  const migrated: Record<string, string> = {}

  // 1) 先解析除 itemZoom 之外的键（itemZoom 依赖 rememberZoom / zoomMax）
  for (const key of keys) {
    if (key === 'itemZoom') continue
    const spec = specFor(key)
    if (backendOk && hasOwn(stored, key)) {
      resolved.set(key, decode(spec, stored[key]))
      continue
    }
    const legacy = legacyRawFor(key)
    if (legacy !== null) {
      const value = decode(spec, legacy)
      resolved.set(key, value)
      if (backendOk) migrated[key] = encode(spec, value)
      continue
    }
    resolved.set(key, decode(spec, spec.default))
  }

  // 旧版把纯黑直接保存在 theme 中：未显式保存过开关时，迁入“暗色默认纯黑”
  const darkDefaultStored =
    (backendOk && hasOwn(stored, 'darkDefaultBlack')) ||
    legacyRawFor('darkDefaultBlack') !== null
  if (!darkDefaultStored && resolved.get('theme') === 'black') {
    resolved.set('darkDefaultBlack', true)
    migrated.darkDefaultBlack = 'true'
  }

  // 2) itemZoom：未开启“记忆缩放”时始终从默认值开始；旧版仅在开启时才保存过缩放值
  {
    const spec = specFor('itemZoom')
    const remember = resolved.get('rememberZoom') as boolean
    const max = resolved.get('zoomMax') as number
    const clampZoom = (value: number): number =>
      roundTo(clampNumber(value, ZOOM_MIN, max), 1)

    if (!remember) {
      resolved.set('itemZoom', clampZoom(decode(spec, spec.default) as number))
    } else if (backendOk && hasOwn(stored, 'itemZoom')) {
      resolved.set('itemZoom', clampZoom(decode(spec, stored.itemZoom) as number))
    } else {
      const legacy = legacyItemZoomRaw()
      if (legacy !== null) {
        const value = clampZoom(decode(spec, legacy) as number)
        resolved.set('itemZoom', value)
        if (backendOk) migrated.itemZoom = encode(spec, value)
      } else {
        resolved.set('itemZoom', clampZoom(decode(spec, spec.default) as number))
      }
    }
  }

  // 3) 写入所有共享 ref（确保每个 schema 键都有对应 ref）
  for (const key of keys) {
    const spec = specFor(key)
    const entry = ensureRef(key, spec)
    entry.value = resolved.get(key)
  }

  // 4) 把迁移结果原子写入后端，成功后清理旧版 localStorage 键
  let canCleanup = false
  if (backendOk) {
    if (Object.keys(migrated).length > 0) {
      try {
        await api.setSettings(migrated)
        canCleanup = true
      } catch (err) {
        console.error('Failed to migrate local settings; keeping legacy localStorage data', err)
      }
    } else {
      canCleanup = true
    }
  }
  if (canCleanup) cleanupLegacyKeys()
}

/** 启动时调用一次：从后端载入全部设置，并在首次运行时迁移旧版 localStorage */
export function initSettings(): Promise<void> {
  if (!initPromise) initPromise = loadSettings()
  return initPromise
}
