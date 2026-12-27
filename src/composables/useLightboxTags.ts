import { computed, reactive, ref } from 'vue'

import type { ImageItem, TagInfo } from '../api/types'
import { saveImageTagsAndSync } from '../stores/coordinator'
import { tagsEnabled } from '../stores/preferences'
import { fetchImageTagNames, fetchRootTags, tagState } from '../stores/tags'
import { imageKey } from '../utils/imageKey'

export type TagReadState = 'loading' | 'ready' | 'error'

/**
 * 灯箱图片的标签读取与保存：
 * - 跨根目录搜索时，当前图片可能属于其他根目录，标签候选单独读取该根的标签列表；
 * - 快速切换图片或连续保存时用递增序号丢弃过期结果；
 * - 仅允许读取成功后编辑，按图片禁用重复提交。
 */
export function useLightboxTags(
  current: () => ImageItem | null,
  fallbackRootId: () => number,
) {
  const tagNames = ref<string[]>([])
  const otherRootTags = ref<TagInfo[]>([])
  const tagReadState = ref<TagReadState>('loading')
  const saving = reactive(new Set<string>())
  let tagNamesSeq = 0

  const tagSaving = computed(() => {
    const item = current()
    return !!item && saving.has(imageKey(item, fallbackRootId()))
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
    // 先同步清空旧标签：切换图片后到新标签返回前，界面不会展示或误保存上一张图的标签
    tagNames.value = []
    otherRootTags.value = []
    tagReadState.value = 'loading'
    const seq = ++tagNamesSeq
    const item = current()
    if (!item || !tagsEnabled.value) return
    const rid = item.rootId ?? fallbackRootId()
    const key = imageKey(item, fallbackRootId())
    const [names, options] = await Promise.all([
      fetchImageTagNames(rid, item.rel),
      tagState.rootId === rid ? [] : fetchRootTags(rid),
    ])
    if (seq !== tagNamesSeq || !isCurrentItem(key)) return
    otherRootTags.value = options
    tagNames.value = names ?? []
    tagReadState.value = names === null ? 'error' : 'ready'
  }

  async function onTagNamesChange(): Promise<void> {
    const item = current()
    if (!item || !tagsEnabled.value || tagReadState.value !== 'ready' || tagSaving.value) return
    const rid = item.rootId ?? fallbackRootId()
    const key = imageKey(item, fallbackRootId())
    saving.add(key)
    try {
      await saveImageTagsAndSync(rid, item.rel, [...tagNames.value])
      // 保存成功后读取规范化的名称；失败则恢复原值。切走又切回时也以写入后的结果为准。
      if (isCurrentItem(key)) await refreshCurrentMeta()
    } finally {
      saving.delete(key)
    }
  }

  return { tagNames, tagReadState, tagSaving, tagOptions, refreshCurrentMeta, onTagNamesChange }
}
