import { createApp } from 'vue'
import ElementPlus from './elementPlus'
import zhCn from 'element-plus/es/locale/lang/zh-cn'

import '@fontsource-variable/plus-jakarta-sans'
import '@fontsource-variable/noto-sans-sc'
import 'element-plus/dist/index.css'
import 'element-plus/theme-chalk/dark/css-vars.css'

import App from './App.vue'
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
    console.error('初始化设置失败，沿用本地默认值', err)
  }
  applyTheme()
  applyAnimationPreference()
  applyBlurPreference()
  await applyTitlebarPreference()
  await initCloseBehavior()
  createApp(App).use(ElementPlus, { locale: zhCn }).mount('#app')
  // 自动更新检测在界面挂载后异步进行，不阻塞启动
  initUpdateChecker()
}

void bootstrap()
