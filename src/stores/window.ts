import { computed, watch } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'

import { nativeTitlebar } from './preferences'

/** 是否显示应用自绘标题栏（隐藏系统原生标题栏） */
export const customTitlebarVisible = computed(() => !nativeTitlebar.value)

/** 按设置切换系统标题栏：false = 隐藏并启用自绘标题栏，true = 恢复系统标题栏 */
export async function applyTitlebarPreference(): Promise<void> {
  try {
    await getCurrentWindow().setDecorations(nativeTitlebar.value)
  } catch (err) {
    console.error('切换窗口标题栏失败', err)
  }
}

watch(nativeTitlebar, () => {
  void applyTitlebarPreference()
})
