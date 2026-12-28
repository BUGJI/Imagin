import type { TagInfo } from '../api/types'

export const NEW_TAG_TARGET = 'new' as const
export type TagMergeTarget = number | typeof NEW_TAG_TARGET | null
export type TagMergeTargetRequest = { id: number } | { name: string }

export interface TagMergeRequest {
  sourceIds: number[]
  target: TagMergeTargetRequest
}

export type TagRenamePlan =
  | { kind: 'rename'; name: string }
  | { kind: 'merge'; duplicate: TagInfo }

export function collectSelectedTags(
  tags: readonly TagInfo[],
  selectedIds: readonly number[],
): TagInfo[] {
  return tags.filter((tag) => selectedIds.includes(tag.id))
}

export function isAllSelected(tags: readonly TagInfo[], selectedIds: readonly number[]): boolean {
  return tags.length > 0 && collectSelectedTags(tags, selectedIds).length === tags.length
}

export function isIndeterminateSelection(
  tags: readonly TagInfo[],
  selectedIds: readonly number[],
): boolean {
  const count = collectSelectedTags(tags, selectedIds).length
  return count > 0 && count < tags.length
}

export function listMergeTargetOptions(
  tags: readonly TagInfo[],
  selectedIds: readonly number[],
): TagInfo[] {
  return collectSelectedTags(tags, selectedIds).length <= 1
    ? tags.filter((tag) => !selectedIds.includes(tag.id))
    : [...tags]
}

export function findResolvedMergeTarget(
  tags: readonly TagInfo[],
  target: TagMergeTarget,
  newName: string,
): TagInfo | null {
  if (typeof target === 'number') {
    return tags.find((tag) => tag.id === target) ?? null
  }
  if (target === NEW_TAG_TARGET) {
    const name = newName.trim()
    if (!name) return null
    return tags.find((tag) => tag.name === name) ?? null
  }
  return null
}

export function mergeTargetDisplayName(
  tags: readonly TagInfo[],
  target: TagMergeTarget,
  newName: string,
): string {
  const resolved = findResolvedMergeTarget(tags, target, newName)
  if (resolved) return resolved.name
  return target === NEW_TAG_TARGET ? newName.trim() : ''
}

export function collectMergeSources(
  tags: readonly TagInfo[],
  selectedIds: readonly number[],
  target: TagMergeTarget,
  newName: string,
): TagInfo[] {
  const targetId = findResolvedMergeTarget(tags, target, newName)?.id ?? null
  return collectSelectedTags(tags, selectedIds).filter((tag) => tag.id !== targetId)
}

export function canSubmitMerge(
  tags: readonly TagInfo[],
  selectedIds: readonly number[],
  target: TagMergeTarget,
  newName: string,
): boolean {
  if (target === null) return false
  if (target === NEW_TAG_TARGET && !newName.trim()) return false
  if (typeof target === 'number' && !findResolvedMergeTarget(tags, target, newName)) return false
  return collectMergeSources(tags, selectedIds, target, newName).length > 0
}

export function createMergeRequest(
  tags: readonly TagInfo[],
  selectedIds: readonly number[],
  target: TagMergeTarget,
  newName: string,
): TagMergeRequest | null {
  if (!canSubmitMerge(tags, selectedIds, target, newName)) return null
  const resolved = findResolvedMergeTarget(tags, target, newName)
  const targetRequest: TagMergeTargetRequest | null = resolved
    ? { id: resolved.id }
    : target === NEW_TAG_TARGET
      ? { name: newName.trim() }
      : null
  if (!targetRequest) return null
  return {
    sourceIds: collectMergeSources(tags, selectedIds, target, newName).map((tag) => tag.id),
    target: targetRequest,
  }
}

export function defaultMergeTarget(
  tags: readonly TagInfo[],
  selectedIds: readonly number[],
): TagMergeTarget {
  const selected = collectSelectedTags(tags, selectedIds)
  return selected.length > 1 ? selected[0]!.id : null
}

export function updateTagSelection(
  selectedIds: readonly number[],
  id: number,
  checked: string | number | boolean,
): number[] {
  if (checked) {
    return selectedIds.includes(id) ? [...selectedIds] : [...selectedIds, id]
  }
  return selectedIds.filter((selected) => selected !== id)
}

export function toggleAllTagSelection(
  tags: readonly TagInfo[],
  checked: string | number | boolean,
): number[] {
  return checked ? tags.map((tag) => tag.id) : []
}

export function pruneSelection(
  tags: readonly TagInfo[],
  selectedIds: readonly number[],
): number[] {
  const ids = new Set(tags.map((tag) => tag.id))
  return selectedIds.some((id) => !ids.has(id))
    ? selectedIds.filter((id) => ids.has(id))
    : [...selectedIds]
}

export function pruneMergeTarget(
  tags: readonly TagInfo[],
  target: TagMergeTarget,
): TagMergeTarget {
  if (typeof target === 'number' && !tags.some((tag) => tag.id === target)) {
    return null
  }
  return target
}

export function planTagRename(
  tags: readonly TagInfo[],
  tag: TagInfo,
  rawName: string,
): TagRenamePlan | null {
  const name = rawName.trim()
  if (!name) return null
  const duplicate = tags.find((item) => item.id !== tag.id && item.name === name)
  if (duplicate) return { kind: 'merge', duplicate }
  return { kind: 'rename', name }
}
