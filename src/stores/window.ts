import { computed, ref, watch } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'

import * as api from '../api/backend'
import { nativeTitlebar } from './preferences'
import { setSettingValue } from './settings'
import { errorText, toast } from './toast'

/** 是否显示应用自绘标题栏（隐藏系统原生标题栏） */
export const customTitlebarVisible = computed(() => !nativeTitlebar.value)

/** “询问”关闭模式下是否正在显示关闭确认框 */
export const closePromptOpen = ref(false)
/** 关闭确认操作进行中，避免重复点击 */
export const closePromptBusy = ref(false)

let unlistenCloseRequested: (() => void) | null = null

/** 按设置切换系统标题栏：false = 隐藏并启用自绘标题栏，true = 恢复系统标题栏 */
export async function applyTitlebarPreference(): Promise<void> {
  try {
    await getCurrentWindow().setDecorations(nativeTitlebar.value)
  } catch (err) {
    console.error('切换窗口标题栏失败', err)
  }
}

/** 注册后端关闭询问事件；需在挂载界面前调用，避免错过首次关闭请求 */
export async function initCloseBehavior(): Promise<void> {
  if (unlistenCloseRequested) return
  try {
    unlistenCloseRequested = await api.onCloseRequested(() => {
      if (!closePromptOpen.value) closePromptOpen.value = true
    })
  } catch (err) {
    console.error('监听关闭询问事件失败', err)
  }
}

/** 处理询问模式下的用户选择：可选记住选择并写回设置 */
export async function resolveClosePrompt(
  action: api.CloseRequestAction,
  remember: boolean,
): Promise<void> {
  if (closePromptBusy.value) return
  closePromptBusy.value = true
  try {
    if (remember) {
      await setSettingValue('closeBehavior', action)
    }
    closePromptOpen.value = false
    await api.resolveCloseRequest(action)
  } catch (err) {
    toast.error(errorText(err))
  } finally {
    closePromptBusy.value = false
  }
}

/** 取消本次关闭，保持窗口打开 */
export function cancelClosePrompt(): void {
  if (closePromptBusy.value) return
  closePromptOpen.value = false
}

watch(nativeTitlebar, () => {
  void applyTitlebarPreference()
})
