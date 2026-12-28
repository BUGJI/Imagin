import type { TagInfo } from '../api/types'
import { clearAllFavorites, toggleFavorite } from './favorites'
import { dropQueuedJob } from './job'
import {
  enterTag,
  exitSpecialView,
  library,
  reloadCurrentView,
  removeRoot,
  syncActiveTagName,
  syncFavoritesItems,
} from './library'
import { deleteTag, mergeTags, renameTag, saveImageTagNames } from './tags'

/**
 * 跨 store 协调层：只调用各 store 的公开 action，不直接写其他 store 的内部状态。
 * 状态归属：
 * - library：根目录列表、当前视图/文件夹/标签视图状态、当前图片列表
 * - favorites：收藏状态与收藏视图数据
 * - tags：当前根标签列表
 * - job：缓存任务队列与进度
 * 跨域流程在这里显式编排，避免组件重复刷新逻辑或隐式订阅链。
 */

/** 切换收藏并同步当前收藏视图中的图片列表。 */
export async function toggleFavoriteAndSync(
  rootId: number,
  rel: string,
): Promise<boolean | null> {
  const result = await toggleFavorite(rootId, rel)
  if (result === null) return null
  if (rootId === library.activeRootId && library.view === 'favorites') {
    syncFavoritesItems()
  }
  return result
}

/** 保存图片标签；若当前处于同一根目录的标签视图则刷新图片列表。 */
export async function saveImageTagsAndSync(
  rootId: number,
  rel: string,
  names: string[],
): Promise<boolean> {
  const ok = await saveImageTagNames(rootId, rel, names)
  if (ok && library.activeRootId === rootId && library.view === 'tag') {
    void reloadCurrentView()
  }
  return ok
}

/** 重命名标签，并同步当前标签视图标题。 */
export async function renameTagAndSync(
  tagId: number,
  name: string,
): Promise<TagInfo | null> {
  const updated = await renameTag(tagId, name)
  if (!updated) return null
  syncActiveTagName(tagId, updated.name)
  return updated
}

/** 合并标签；若当前查看的源标签被合并则切换到目标标签，否则刷新受影响的标签视图。 */
export async function mergeTagsAndSync(
  rootId: number,
  sourceIds: number[],
  target: { id: number } | { name: string },
): Promise<TagInfo | null> {
  const merged = await mergeTags(rootId, sourceIds, target)
  if (!merged) return null
  if (library.activeRootId === rootId && library.view === 'tag') {
    const activeTagId = library.activeTagId
    if (activeTagId === null) return merged
    if (activeTagId === merged.id) {
      await reloadCurrentView()
    } else if (sourceIds.includes(activeTagId)) {
      await enterTag(merged.id, merged.name)
    }
  }
  return merged
}

/** 删除标签，并退出/刷新当前受影响的标签视图。 */
export async function deleteTagAndSync(tagId: number): Promise<boolean> {
  const ok = await deleteTag(tagId)
  if (!ok) return false
  if (library.view === 'tag') {
    if (library.activeTagId === tagId) await exitSpecialView()
    else await reloadCurrentView()
  }
  return true
}

/** 清空当前根目录收藏，并同步当前收藏视图。 */
export async function clearFavoritesAndSync(rootId: number): Promise<boolean> {
  const ok = await clearAllFavorites(rootId)
  if (ok && library.view === 'favorites') await reloadCurrentView()
  return ok
}

/**
 * 移除根目录并清理其本地任务队列。
 * 后端可能已完成移除但缓存清理报错，因此无论是否抛错都根据最新根目录列表决定是否丢弃任务。
 */
export async function removeRootAndCleanup(
  rootId: number,
  deleteCache: boolean,
): Promise<void> {
  let failure: unknown = null
  try {
    await removeRoot(rootId, deleteCache)
  } catch (err) {
    failure = err
  }
  if (!library.roots.some((root) => root.id === rootId)) {
    dropQueuedJob(rootId)
  }
  if (failure !== null) throw failure
}
