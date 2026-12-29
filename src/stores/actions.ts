import { ref } from 'vue'

import { pickFolder } from '../api/backend'
import { t } from '../i18n'
import { enqueue } from './job'
import { addFolder } from './library'
import { rootDisplayName } from './rootPrefs'
import { toast } from './toast'

export const addingFolder = ref(false)
let additions = Promise.resolve()

/**
 * 选择文件夹 → 注册 → 刷新列表 → 自动开始扫描与缩略图缓存任务。
 * 传入 path 时跳过系统选择框（用于拖放文件夹到窗口）。
 */
export async function addFolderFlow(path?: string): Promise<void> {
  // 忽略重复打开选择器的请求，但不能丢掉另一次拖放携带的路径。
  if (path === undefined && addingFolder.value) return
  addingFolder.value = true
  const task = additions.then(() => addOneFolder(path))
  additions = task
  try {
    await task
  } finally {
    if (additions === task) addingFolder.value = false
  }
}

async function addOneFolder(path?: string): Promise<void> {
  try {
    const folder = path ?? (await pickFolder())
    if (!folder) return
    const root = await addFolder(folder)
    toast.success(t('actions.added', { name: rootDisplayName(root) }))
    enqueue(root.id, 'update')
  } catch (err) {
    toast.error(err)
  }
}
