import type { ImageItem } from '../api/types'
import { imageVersionKey, origImageVersion } from '../utils/imageKey'
import { imageUrl } from '../utils/url'

// 与后端 is_browser_decodable 对齐：WebView 无法直接解码的格式不预载原图
const BROWSER_DECODABLE_EXTENSIONS = new Set(['png', 'jpg', 'jpeg', 'gif', 'bmp', 'ico', 'webp'])
const PRELOAD_DELAY_MS = 150

/**
 * 灯箱邻图预载与解码失败记录：
 * - 记录本次会话中确认无法解码的图片（按文件版本区分），←/→ 切换时跳过；
 * - 按设置预载相邻原图，保留附近在途请求，仅取消距离过远的项。
 */
export function useLightboxPreload(
  items: () => ImageItem[],
  index: () => number,
  fallbackRootId: () => number,
  policy: () => { radius: number; defer: boolean },
) {
  const failedKeys = new Set<string>()
  const preloads = new Map<string, HTMLImageElement>()
  let timer: ReturnType<typeof setTimeout> | undefined

  function isFailed(item: ImageItem): boolean {
    return failedKeys.has(imageVersionKey(item, fallbackRootId()))
  }

  function markFailed(item: ImageItem): void {
    failedKeys.add(imageVersionKey(item, fallbackRootId()))
  }

  function preloadNeighbors(): void {
    const { radius, defer } = policy()
    if (radius === 0) {
      cancelPreload()
      return
    }
    clearTimeout(timer)
    if (defer) {
      // 快速翻页只保留最后一次预载计划，不影响当前原图的加载。
      timer = setTimeout(() => loadNeighbors(radius), PRELOAD_DELAY_MS)
    } else {
      loadNeighbors(radius)
    }
  }

  function loadNeighbors(radius: number): void {
    const list = items()
    const at = index()
    const currentKey = list[at] && imageVersionKey(list[at], fallbackRootId())
    const count = list.length
    const want = new Map<string, { item: ImageItem; distance: number }>()
    if (count > 1) {
      for (let delta = -radius; delta <= radius; delta++) {
        if (delta === 0) continue
        const item = list[at + delta]
        if (!item) continue
        const key = imageVersionKey(item, fallbackRootId())
        if (key === currentKey) continue
        if (failedKeys.has(key)) continue
        if (!BROWSER_DECODABLE_EXTENSIONS.has(item.ext.toLowerCase())) continue
        want.set(key, { item, distance: Math.abs(delta) })
      }
    }
    for (const [key, img] of preloads) {
      if (!want.has(key)) {
        try {
          img.src = ''
        } catch {
          // ignore
        }
        preloads.delete(key)
      }
    }
    for (const [key, { item, distance }] of want) {
      if (preloads.has(key)) continue
      const img = new Image()
      img.decoding = 'async'
      try {
        ;(img as HTMLImageElement & { fetchPriority?: string }).fetchPriority =
          distance <= 1 ? 'auto' : 'low'
      } catch {
        // ignore
      }
      img.src = imageUrl(
        item.rootId ?? fallbackRootId(),
        item.rel,
        'orig',
        origImageVersion(item),
      )
      preloads.set(key, img)
    }
  }

  function cancelPreload(): void {
    clearTimeout(timer)
    for (const img of preloads.values()) {
      try {
        img.src = ''
      } catch {
        // ignore
      }
    }
    preloads.clear()
  }

  return { isFailed, markFailed, preloadNeighbors, cancelPreload }
}
