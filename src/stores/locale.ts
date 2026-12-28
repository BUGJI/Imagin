import { watch } from 'vue'

import * as api from '../api/backend'
import {
  resolveLocale,
  setI18nLocale,
  type LanguagePreference,
  type Locale,
} from '../i18n'
import { useSetting } from './settings'

export const language = useSetting('language')

let started = false

function applyLanguage(preference: LanguagePreference): void {
  const locale: Locale = resolveLocale(preference)
  setI18nLocale(locale)
  // 系统托盘菜单在 Rust 侧构建，语言变化后通知后端重建菜单文案
  void api.setTrayLanguage(locale).catch((err) => {
    console.error('Failed to sync tray language', err)
  })
}

/** 启动时调用一次：应用已保存的语言偏好，并监听之后的切换 */
export function initLocale(): void {
  if (started) return
  started = true
  applyLanguage(language.value)
  watch(language, applyLanguage)
}
