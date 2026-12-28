import { ElMessageBox } from 'element-plus'

import * as api from '../api/backend'
import type { RootInfo } from '../api/types'
import { t } from '../i18n'
import { enqueue } from './job'
import { library, refreshRoots } from './library'
import { rootDisplayName, setRootAlias } from './rootPrefs'
import { toast } from './toast'

/** 弹出输入框重命名文件夹的显示名（仅应用内别名，不改磁盘目录名） */
export async function promptRenameRoot(root: RootInfo): Promise<void> {
  try {
    const { value } = await ElMessageBox.prompt(
      t('rootActions.renameMessage'),
      t('rootActions.renameTitle'),
      {
        inputValue: rootDisplayName(root),
        inputPlaceholder: root.name,
        confirmButtonText: t('common.save'),
        cancelButtonText: t('common.cancel'),
        inputValidator: (raw?: string) => {
          const value = (raw ?? '').trim()
          if (value.length > 48) return t('rootActions.nameTooLong')
          if (/[\r\n]/.test(raw ?? '')) return t('rootActions.nameNewline')
          return true
        },
      },
    )
    const alias = value.trim()
    setRootAlias(root.path, alias)
    toast.success(
      alias
        ? t('rootActions.renamed', { name: alias })
        : t('rootActions.restoredName', { name: root.name }),
    )
  } catch {
    // 用户取消
  }
}

/** 在系统资源管理器 / 访达中打开根目录 */
export async function openRootFolder(root: RootInfo): Promise<void> {
  try {
    await api.openRoot(root.id)
  } catch (err) {
    toast.error(err)
  }
}

/** 开始增量更新索引（加入缓存任务队列） */
export function startRootUpdate(root: RootInfo): void {
  if (enqueue(root.id, 'update')) {
    toast.info(t('rootActions.startedUpdate', { name: rootDisplayName(root) }))
  }
}

/** 重新检查所有根目录路径是否可用 */
export async function recheckRootPaths(silent = false): Promise<void> {
  try {
    await refreshRoots()
    if (!silent) toast.success(t('rootActions.recheckedAll'))
  } catch (err) {
    toast.error(err)
  }
}

/** 重新检测单个根目录路径，并提示结果 */
export async function recheckRootPath(root: RootInfo): Promise<void> {
  try {
    await refreshRoots()
  } catch (err) {
    toast.error(err)
    return
  }
  const next = library.roots.find((item) => item.id === root.id)
  if (!next) return
  if (next.available) toast.success(t('rootActions.pathAvailable', { name: rootDisplayName(next) }))
  else toast.info(t('rootActions.pathStillUnavailable', { name: rootDisplayName(next) }))
}
