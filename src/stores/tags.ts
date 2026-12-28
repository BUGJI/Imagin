import { reactive } from 'vue'

import * as api from '../api/backend'
import type { TagInfo } from '../api/types'
import { toast } from './toast'

export const tagState = reactive({
  rootId: null as number | null,
  tags: [] as TagInfo[],
})

let loadSeq = 0

export async function loadTags(rootId: number | null): Promise<void> {
  const seq = ++loadSeq
  if (tagState.rootId !== rootId) tagState.tags = []
  tagState.rootId = rootId
  if (rootId === null) return
  try {
    const tags = await api.listTags(rootId)
    if (seq !== loadSeq) return
    tagState.tags = tags
  } catch (err) {
    if (seq === loadSeq) {
      tagState.tags = []
      toast.error(err)
    }
  }
}

export function findTag(id: number | null): TagInfo | null {
  if (id === null) return null
  return tagState.tags.find((tag) => tag.id === id) ?? null
}

export async function createTag(rootId: number, name: string): Promise<TagInfo | null> {
  try {
    const tag = await api.createTag(rootId, name)
    if (tagState.rootId === rootId) await loadTags(rootId)
    return tag
  } catch (err) {
    toast.error(err)
    return null
  }
}

export async function renameTag(tagId: number, name: string): Promise<TagInfo | null> {
  try {
    const tag = await api.renameTag(tagId, name)
    const rootId = tagState.rootId
    if (rootId !== null) await loadTags(rootId)
    return tag
  } catch (err) {
    toast.error(err)
    return null
  }
}

/** 合并标签到已有目标（{ id }）或按名称查找/新建目标（{ name }）。 */
export async function mergeTags(
  rootId: number,
  sourceIds: number[],
  target: { id: number } | { name: string },
): Promise<TagInfo | null> {
  try {
    const tag = await api.mergeTags(
      rootId,
      sourceIds,
      'id' in target ? target.id : null,
      'name' in target ? target.name : null,
    )
    if (tagState.rootId === rootId) await loadTags(rootId)
    return tag
  } catch (err) {
    toast.error(err)
    return null
  }
}

export async function deleteTag(tagId: number): Promise<boolean> {
  try {
    await api.deleteTag(tagId)
    const rootId = tagState.rootId
    if (rootId !== null) await loadTags(rootId)
    return true
  } catch (err) {
    toast.error(err)
    return false
  }
}

/** null 表示读取失败。保存会替换全部标签，不能把失败当作空列表。 */
export async function fetchImageTagNames(rootId: number, rel: string): Promise<string[] | null> {
  try {
    return await api.getImageTagNames(rootId, rel)
  } catch {
    return null
  }
}

/** 读取任意根目录的标签列表（跨根目录搜索时，灯箱编辑其他根的图片标签用）。 */
export async function fetchRootTags(rootId: number): Promise<TagInfo[]> {
  try {
    return await api.listTags(rootId)
  } catch {
    return []
  }
}

export async function saveImageTagNames(
  rootId: number,
  rel: string,
  names: string[],
): Promise<boolean> {
  try {
    const tags = await api.setImageTagNames(rootId, rel, names)
    // 只有当前根目录的标签列表由侧栏/灯箱共享；其他根目录不覆盖当前根的 tagState
    if (tagState.rootId === rootId) tagState.tags = tags
    return true
  } catch (err) {
    toast.error(err)
    return false
  }
}
