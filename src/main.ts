import { createApp } from 'vue'
import ElementPlus from './elementPlus'
import { i18n } from './i18n'

import '@fontsource-variable/plus-jakarta-sans'
import '@fontsource-variable/noto-sans-sc'
import 'element-plus/dist/index.css'
import 'element-plus/theme-chalk/dark/css-vars.css'

import App from './App.vue'
import { initLocale } from './stores/locale'
import { applyAnimationPreference, applyBlurPreference } from './stores/preferences'
import { initSettings } from './stores/settings'
import { applyTheme } from './stores/theme'
import { initUpdateChecker } from './stores/updater'
import { applyTitlebarPreference, initCloseBehavior } from './stores/window'
import './styles/main.css'

async function bootstrap(): Promise<void> {
  // 先从后端载入设置（首次启动会迁移旧版 localStorage），再应用主题与挂载界面
  try {
    await initSettings()
  } catch (err) {
    console.error('Failed to initialize settings; using local defaults', err)
  }
  initLocale()
  applyTheme()
  applyAnimationPreference()
  applyBlurPreference()
  await applyTitlebarPreference()
  await initCloseBehavior()
  createApp(App).use(i18n).use(ElementPlus).mount('#app')
  // 自动更新检测在界面挂载后异步进行，不阻塞启动
  initUpdateChecker()
}

void bootstrap()
