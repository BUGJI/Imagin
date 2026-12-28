import { createI18n } from 'vue-i18n'

import enUS from './locales/en-US'
import zhCN, { type MessageSchema } from './locales/zh-CN'

export const SUPPORTED_LOCALES = ['zh-CN', 'en-US'] as const
export type Locale = (typeof SUPPORTED_LOCALES)[number]
export type LanguagePreference = 'system' | Locale

export const i18n = createI18n({
  legacy: false,
  locale: 'zh-CN' as Locale,
  fallbackLocale: 'zh-CN' as Locale,
  messages: {
    'zh-CN': zhCN,
    'en-US': enUS,
  },
})

interface LooseComposer {
  locale: { value: string }
  t: (...args: never[]) => string
  te: (key: string) => boolean
  tm: (key: string) => unknown
}

function composer(): LooseComposer {
  return i18n.global as unknown as LooseComposer
}

/** 按系统语言在已支持语言中做选择：中文系统用简体中文，其余回退英文 */
export function detectSystemLocale(systemLanguage?: string): Locale {
  const raw =
    systemLanguage ??
    (typeof navigator !== 'undefined' && typeof navigator.language === 'string'
      ? navigator.language
      : '')
  return raw.toLowerCase().startsWith('zh') ? 'zh-CN' : 'en-US'
}

/** 把设置项中的语言偏好解析为实际生效的 locale */
export function resolveLocale(
  preference: LanguagePreference,
  systemLanguage?: string,
): Locale {
  if (preference === 'zh-CN' || preference === 'en-US') return preference
  return detectSystemLocale(systemLanguage)
}

export function getCurrentLocale(): Locale {
  const value = composer().locale.value
  return value === 'en-US' ? 'en-US' : 'zh-CN'
}

/** 切换 vue-i18n 当前语言，并同步 HTML lang 属性 */
export function setI18nLocale(locale: Locale): void {
  composer().locale.value = locale
  if (typeof document !== 'undefined') {
    document.documentElement.lang = locale
  }
}

export { type MessageSchema }

/** 全局翻译函数（适用于 store / 工具模块与模板） */
export function t(key: string, params?: Record<string, unknown>): string {
  return composer().t(key as never, (params ?? {}) as never)
}

/** 带复数形式的翻译：count 同时用于选择单复数与插值 */
export function tp(key: string, count: number, params?: Record<string, unknown>): string {
  const all = { count, ...params }
  // vue-i18n 的调用顺序是 t(key, named, plural)，传反会丢掉具名参数
  return composer().t(key as never, all as never, count as never)
}

/** 当前语言是否存在该消息键 */
export function te(key: string): boolean {
  return composer().te(key)
}

/** 读取消息中的字符串数组（如搜索关键词） */
export function tList(key: string): string[] {
  const raw = composer().tm(key)
  if (!Array.isArray(raw)) return []
  return raw.filter((item): item is string => typeof item === 'string')
}
