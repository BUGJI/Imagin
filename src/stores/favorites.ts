import { reactive } from 'vue'

import * as api from '../api/backend'
import type { ImageItem } from '../api/types'
import { toast } from './toast'

export const favorites = reactive({
  rootId: null as number | null,
  /** 各根目录的收藏相对路径集合（跨根目录搜索时需要判断任意根的收藏状态） */
  byRoot: {} as Record<number, Set<string>>,
  items: [] as ImageItem[],
  loading: false,
})

let loadSeq = 0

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
    const [rels, items] = await Promise.all([
      api.listFavoriteRels(rootId),
      api.listFavorites(rootId),
    ])
    if (seq !== loadSeq) return
    favorites.byRoot[rootId] = new Set(rels)
    favorites.items = items
  } catch (err) {
    if (seq === loadSeq) {
      favorites.byRoot[rootId] = new Set()
      favorites.items = []
      toast.error(err)
    }
  } finally {
    if (seq === loadSeq) favorites.loading = false
  }
}

/** 确保所有根目录的收藏路径集合已加载，供跨根目录搜索判断星标状态。 */
export async function loadFavoriteRelsForRoots(rootIds: number[]): Promise<void> {
  const missing = rootIds.filter((id) => !(id in favorites.byRoot))
  if (missing.length === 0) return
  await Promise.all(
    missing.map(async (id) => {
      try {
        const rels = await api.listFavoriteRels(id)
        favorites.byRoot[id] = new Set(rels)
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
      const rels = await api.listFavoriteRels(rootId)
      favorites.byRoot[rootId] = new Set(rels)
    } catch {
      favorites.byRoot[rootId] = new Set()
    }
  }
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
    try {
      favorites.items = await api.listFavorites(rootId)
    } catch {
      // 列表刷新失败不影响收藏状态本身
    }
  }
  return next
}

export async function clearAllFavorites(rootId: number): Promise<boolean> {
  try {
    await api.clearFavorites(rootId)
    favorites.byRoot[rootId] = new Set()
    if (favorites.rootId === rootId) {
      favorites.items = []
    }
    return true
  } catch (err) {
    toast.error(err)
    return false
  }
}
