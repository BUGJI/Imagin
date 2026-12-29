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

  // 预载按实际原图 URL 复用；缩略图重建只应影响失败记录。
  function originalUrl(item: ImageItem): string {
    return imageUrl(item.rootId ?? fallbackRootId(), item.rel, 'orig', origImageVersion(item))
  }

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
    const currentUrl = list[at] && originalUrl(list[at])
    const want = new Map<string, number>()
    for (let delta = -radius; delta <= radius; delta++) {
      if (delta === 0) continue
      const item = list[at + delta]
      if (!item || isFailed(item)) continue
      if (!BROWSER_DECODABLE_EXTENSIONS.has(item.ext.toLowerCase())) continue
      const url = originalUrl(item)
      if (url !== currentUrl) want.set(url, Math.abs(delta))
    }
    for (const [url, img] of preloads) {
      // 切图时主图节点尚未挂载，清空刚进入前台的预载会中断在途请求。
      if (url !== currentUrl && !want.has(url)) {
        try {
          img.src = ''
        } catch {
          // ignore
        }
        preloads.delete(url)
      }
    }
    for (const [url, distance] of want) {
      if (preloads.has(url)) continue
      const img = new Image()
      img.decoding = 'async'
      try {
        ;(img as HTMLImageElement & { fetchPriority?: string }).fetchPriority =
          distance <= 1 ? 'auto' : 'low'
      } catch {
        // ignore
      }
      img.src = url
      preloads.set(url, img)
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
