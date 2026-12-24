import { ElMessageBox } from 'element-plus'

import * as api from '../api/backend'
import type { RootInfo } from '../api/types'
import { enqueue } from './job'
import { library, refreshRoots } from './library'
import { rootDisplayName, setRootAlias } from './rootPrefs'
import { toast } from './toast'

/** 弹出输入框重命名文件夹的显示名（仅应用内别名，不改磁盘目录名） */
export async function promptRenameRoot(root: RootInfo): Promise<void> {
  try {
    const { value } = await ElMessageBox.prompt(
      `仅修改应用内显示名，不重命名磁盘文件夹。留空恢复原名。`,
      '重命名文件夹',
      {
        inputValue: rootDisplayName(root),
        inputPlaceholder: root.name,
        confirmButtonText: '保存',
        cancelButtonText: '取消',
        inputValidator: (raw: string) => {
          const value = (raw ?? '').trim()
          if (value.length > 48) return '名称不能超过 48 个字符'
          if (/[\r\n]/.test(raw ?? '')) return '名称不能包含换行'
          return true
        },
      },
    )
    const alias = value.trim()
    setRootAlias(root.path, alias)
    toast.success(alias ? `已重命名为「${alias}」` : `已恢复原名「${root.name}」`)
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
    toast.info(`开始更新索引「${rootDisplayName(root)}」`)
  }
}

/** 重新检查所有根目录路径是否可用 */
export async function recheckRootPaths(silent = false): Promise<void> {
  try {
    await refreshRoots()
    if (!silent) toast.success('已重新检测文件夹状态')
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
  if (next.available) toast.success(`「${rootDisplayName(next)}」路径可用`)
  else toast.info(`「${rootDisplayName(next)}」路径仍不可用`)
}
