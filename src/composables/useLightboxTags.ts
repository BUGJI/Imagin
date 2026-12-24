import { computed, reactive, ref } from 'vue'

import type { ImageItem, TagInfo } from '../api/types'
import { saveImageTagsAndSync } from '../stores/coordinator'
import { tagsEnabled } from '../stores/preferences'
import { fetchImageTagNames, fetchRootTags, tagState } from '../stores/tags'
import { imageKey } from '../utils/imageKey'

/**
 * 灯箱图片的标签读取与保存：
 * - 跨根目录搜索时，当前图片可能属于其他根目录，标签候选单独读取该根的标签列表；
 * - 快速切换图片或连续保存时用递增序号丢弃过期结果；
 * - 按图片维护在途保存计数，用于禁用重复提交。
 */
export function useLightboxTags(
  current: () => ImageItem | null,
  fallbackRootId: () => number,
) {
  const tagNames = ref<string[]>([])
  const otherRootTags = ref<TagInfo[]>([])
  const tagSavingCounts = reactive(new Map<string, number>())
  let tagNamesSeq = 0

  const tagSaving = computed(() => {
    const item = current()
    return item ? (tagSavingCounts.get(imageKey(item, fallbackRootId())) ?? 0) > 0 : false
  })

  const tagOptions = computed<TagInfo[]>(() => {
    const item = current()
    const rid = item?.rootId ?? fallbackRootId()
    return tagState.rootId === rid ? tagState.tags : otherRootTags.value
  })

  function isCurrentItem(key: string): boolean {
    const item = current()
    return item !== null && imageKey(item, fallbackRootId()) === key
  }

  async function refreshCurrentMeta(): Promise<void> {
    const item = current()
    if (!item || !tagsEnabled.value) {
      tagNamesSeq++
      tagNames.value = []
      otherRootTags.value = []
      return
    }
    const rid = item.rootId ?? fallbackRootId()
    const key = imageKey(item, fallbackRootId())
    const seq = ++tagNamesSeq
    // 先同步清空旧标签：切换图片后到新标签返回前，界面不会展示或误保存上一张图的标签
    tagNames.value = []
    otherRootTags.value = []
    // 当前图片属于其他根目录时，单独读取该根的标签列表
    if (tagState.rootId !== rid) {
      const tags = await fetchRootTags(rid)
      if (seq !== tagNamesSeq || !isCurrentItem(key)) return
      otherRootTags.value = tags
    }
    const names = await fetchImageTagNames(rid, item.rel)
    if (seq === tagNamesSeq && isCurrentItem(key)) tagNames.value = names
  }

  async function onTagNamesChange(): Promise<void> {
    const item = current()
    if (!item) return
    const rid = item.rootId ?? fallbackRootId()
    const key = imageKey(item, fallbackRootId())
    const seq = ++tagNamesSeq
    const names = [...tagNames.value]
    tagSavingCounts.set(key, (tagSavingCounts.get(key) ?? 0) + 1)
    try {
      const ok = await saveImageTagsAndSync(rid, item.rel, names)
      if (!ok) {
        const refreshed = await fetchImageTagNames(rid, item.rel)
        if (seq === tagNamesSeq && isCurrentItem(key)) tagNames.value = refreshed
        return
      }
      const refreshed = await fetchImageTagNames(rid, item.rel)
      if (seq === tagNamesSeq && isCurrentItem(key)) tagNames.value = refreshed
      if (isCurrentItem(key) && tagState.rootId !== rid) {
        const tags = await fetchRootTags(rid)
        if (seq === tagNamesSeq && isCurrentItem(key)) otherRootTags.value = tags
      }
    } finally {
      const remaining = (tagSavingCounts.get(key) ?? 1) - 1
      if (remaining > 0) tagSavingCounts.set(key, remaining)
      else tagSavingCounts.delete(key)
    }
  }

  return { tagNames, tagSaving, tagOptions, refreshCurrentMeta, onTagNamesChange }
}
