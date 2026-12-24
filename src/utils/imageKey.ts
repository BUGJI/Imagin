import type { ImageItem } from '../api/types'

/** 图片在所属根目录中的唯一标识（跨根目录搜索时以图片自带的 rootId 为准）。 */
export function imageKey(item: ImageItem, fallbackRootId: number): string {
  return `${item.rootId ?? fallbackRootId}:${item.rel}`
}

/** 带文件版本信息的标识：文件变化或缩略图重建后，旧记录自动失效。 */
export function imageVersionKey(item: ImageItem, fallbackRootId: number): string {
  return `${imageKey(item, fallbackRootId)}:${item.mtime}:${item.mtimeRemNs}:${item.size}:${item.hasThumb ? 1 : 0}:${item.thumbVersion}`
}

/**
 * 原图缓存版本：mtime（毫秒）+ 毫秒内余数纳秒 + 文件大小。
 * 任一字段变化都会生成新 URL，用于长期 immutable 缓存；扫描更新索引后版本随之变化。
 */
export function origImageVersion(
  item: Pick<ImageItem, 'mtime' | 'mtimeRemNs' | 'size'>,
): string {
  return `${item.mtime}-${item.mtimeRemNs ?? 0}-${item.size}`
}
