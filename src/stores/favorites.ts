import { reactive, shallowRef } from 'vue'

import * as api from '../api/backend'
import type { ImageItem } from '../api/types'
import { toast } from './toast'

export const favorites = reactive({
  rootId: null as number | null,
  /** 各根目录的收藏相对路径集合（跨根目录搜索时需要判断任意根的收藏状态） */
  byRoot: {} as Record<number, Set<string>>,
  // 与图库共享整批替换的只读快照，避免对每张收藏图创建深层代理。
  items: shallowRef<ImageItem[]>([]),
  loading: false,
})

let loadSeq = 0
const pendingRels = new Map<number, Promise<void>>()

/** 搜索预取、切换目录和首次点星共享在途请求。显式刷新时仍从数据库读取。 */
async function loadFavoriteRels(rootId: number): Promise<void> {
  const pending = pendingRels.get(rootId)
  if (pending) return pending
  const request = api.listFavoriteRels(rootId).then((rels) => {
    if (pendingRels.get(rootId) === request) favorites.byRoot[rootId] = new Set(rels)
  })
  pendingRels.set(rootId, request)
  try {
    await request
  } finally {
    if (pendingRels.get(rootId) === request) pendingRels.delete(rootId)
  }
}

export function isFavorite(rootId: number | null | undefined, rel: string): boolean {
  if (rootId === null || rootId === undefined) return false
  return favorites.byRoot[rootId]?.has(rel) ?? false
}

/** 加载某根目录的收藏路径集合 + 完整图片列表（收藏视图直接复用 items）。 */
export async function loadFavorites(rootId: number | null): Promise<void> {
  const seq = ++loadSeq
  if (favorites.rootId !== rootId) {
    favorites.items = []
  }
  favorites.rootId = rootId
  if (rootId === null) {
    favorites.loading = false
    return
  }
  favorites.loading = true
  try {
    const [, items] = await Promise.all([
      loadFavoriteRels(rootId),
      api.listFavorites(rootId),
    ])
    if (seq !== loadSeq) return
    favorites.items = items
  } catch (err) {
    if (seq === loadSeq) {
      favorites.items = []
      toast.error(err)
    }
  } finally {
    if (seq === loadSeq) favorites.loading = false
  }
}

/** 按需加载搜索命中的根目录的收藏路径集合，供跨根目录搜索判断星标状态。 */
export async function loadFavoriteRelsForRoots(rootIds: number[]): Promise<void> {
  const missing = rootIds.filter((id) => !(id in favorites.byRoot))
  if (missing.length === 0) return
  await Promise.all(
    missing.map(async (id) => {
      try {
        await loadFavoriteRels(id)
      } catch {
        // 单个根失败不影响其他根
      }
    }),
  )
}

/**
 * 切换收藏状态（乐观更新）。返回切换后的状态；失败返回 null。
 * 成功后刷新当前根的收藏列表供收藏视图使用。
 */
export async function toggleFavorite(rootId: number, rel: string): Promise<boolean | null> {
  if (!(rootId in favorites.byRoot)) {
    try {
      await loadFavoriteRels(rootId)
    } catch (err) {
      toast.error(err)
      return null
    }
    // 尚未读到星标时界面显示空星。若已收藏，首次点击只确认状态，避免误取消。
    if (isFavorite(rootId, rel)) return true
  }
  // 丢弃写入前已发出的星标查询，避免旧结果覆盖乐观更新。
  pendingRels.delete(rootId)
  const set = favorites.byRoot[rootId]!
  const next = !set.has(rel)
  if (next) set.add(rel)
  else set.delete(rel)
  try {
    await api.setFavorite(rootId, rel, next)
  } catch (err) {
    if (next) set.delete(rel)
    else set.add(rel)
    toast.error(err)
    return null
  }
  if (favorites.rootId === rootId) {
    // 与切换目录、再次点星和清空收藏共享序号，防止迟到的列表覆盖新状态。
    const seq = ++loadSeq
    try {
      const items = await api.listFavorites(rootId)
      if (seq === loadSeq) favorites.items = items
    } catch {
      // 列表刷新失败不影响收藏状态本身
    } finally {
      if (seq === loadSeq) favorites.loading = false
    }
  }
  return next
}

export async function clearAllFavorites(rootId: number): Promise<boolean> {
  try {
    await api.clearFavorites(rootId)
    pendingRels.delete(rootId)
    favorites.byRoot[rootId] = new Set()
    if (favorites.rootId === rootId) {
      loadSeq++
      favorites.loading = false
      favorites.items = []
    }
    return true
  } catch (err) {
    toast.error(err)
    return false
  }
}
