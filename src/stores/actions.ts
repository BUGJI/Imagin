import { ref } from 'vue'

import { pickFolder } from '../api/backend'
import { t } from '../i18n'
import { enqueue } from './job'
import { addFolder } from './library'
import { rootDisplayName } from './rootPrefs'
import { toast } from './toast'

export const addingFolder = ref(false)

/**
 * 选择文件夹 → 注册 → 刷新列表 → 自动开始扫描与缩略图缓存任务。
 * 传入 path 时跳过系统选择框（用于拖放文件夹到窗口）。
 */
export async function addFolderFlow(path?: string): Promise<void> {
  if (addingFolder.value) return
  addingFolder.value = true
  try {
    const folder = path ?? (await pickFolder())
    if (!folder) return
    const root = await addFolder(folder)
    toast.success(t('actions.added', { name: rootDisplayName(root) }))
    enqueue(root.id, 'update')
  } catch (err) {
    toast.error(err)
  } finally {
    addingFolder.value = false
  }
}
