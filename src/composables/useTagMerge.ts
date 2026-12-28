import { computed, ref, watch } from 'vue'

import type { TagInfo } from '../api/types'
import { mergeTagsAndSync } from '../stores/coordinator'
import { tagState } from '../stores/tags'
import {
  canSubmitMerge,
  collectMergeSources,
  collectSelectedTags,
  createMergeRequest,
  defaultMergeTarget,
  findResolvedMergeTarget,
  isAllSelected,
  isIndeterminateSelection,
  listMergeTargetOptions,
  mergeTargetDisplayName,
  pruneMergeTarget,
  pruneSelection,
  toggleAllTagSelection,
  updateTagSelection,
  type TagMergeTarget,
} from '../utils/tagMerge'

export interface TagMergeResult {
  merged: TagInfo
  sourceCount: number
}

export function useTagMerge(rootId: () => number | null) {
  const selectedIds = ref<number[]>([])
  const mergeDialogVisible = ref(false)
  const mergeTarget = ref<TagMergeTarget>(null)
  const mergeNewName = ref('')
  const mergeBusy = ref(false)

  const selectedTags = computed(() => collectSelectedTags(tagState.tags, selectedIds.value))
  const allSelected = computed(() => isAllSelected(tagState.tags, selectedIds.value))
  const someSelected = computed(() => isIndeterminateSelection(tagState.tags, selectedIds.value))
  const mergeTargetOptions = computed(() =>
    listMergeTargetOptions(tagState.tags, selectedIds.value),
  )
  const mergeTargetResolved = computed(() =>
    findResolvedMergeTarget(tagState.tags, mergeTarget.value, mergeNewName.value),
  )
  const mergeTargetName = computed(() =>
    mergeTargetDisplayName(tagState.tags, mergeTarget.value, mergeNewName.value),
  )
  const mergeSourceTags = computed(() =>
    collectMergeSources(tagState.tags, selectedIds.value, mergeTarget.value, mergeNewName.value),
  )
  const mergeValid = computed(() =>
    canSubmitMerge(tagState.tags, selectedIds.value, mergeTarget.value, mergeNewName.value),
  )

  watch(rootId, () => {
    selectedIds.value = []
    mergeDialogVisible.value = false
    mergeTarget.value = null
    mergeNewName.value = ''
  })

  watch(
    () => tagState.tags,
    (tags) => {
      selectedIds.value = pruneSelection(tags, selectedIds.value)
      mergeTarget.value = pruneMergeTarget(tags, mergeTarget.value)
    },
  )

  function toggleSelect(id: number, checked: string | number | boolean): void {
    selectedIds.value = updateTagSelection(selectedIds.value, id, checked)
  }

  function toggleSelectAll(checked: string | number | boolean): void {
    selectedIds.value = toggleAllTagSelection(tagState.tags, checked)
  }

  function openMergeDialog(): void {
    if (!selectedTags.value.length) return
    mergeNewName.value = ''
    mergeTarget.value = defaultMergeTarget(tagState.tags, selectedIds.value)
    mergeDialogVisible.value = true
  }

  function closeMergeDialog(): void {
    if (mergeBusy.value) return
    mergeDialogVisible.value = false
  }

  function onMergeDialogVisible(visible: boolean): void {
    if (visible) mergeDialogVisible.value = true
    else closeMergeDialog()
  }

  async function confirmMerge(): Promise<TagMergeResult | null> {
    const rid = rootId()
    if (rid === null || mergeBusy.value) return null
    const request = createMergeRequest(
      tagState.tags,
      selectedIds.value,
      mergeTarget.value,
      mergeNewName.value,
    )
    if (!request) return null
    mergeBusy.value = true
    try {
      const merged = await mergeTagsAndSync(rid, request.sourceIds, request.target)
      if (!merged) return null
      mergeDialogVisible.value = false
      selectedIds.value = []
      return { merged, sourceCount: request.sourceIds.length }
    } finally {
      mergeBusy.value = false
    }
  }

  return {
    selectedIds,
    mergeDialogVisible,
    mergeTarget,
    mergeNewName,
    mergeBusy,
    selectedTags,
    allSelected,
    someSelected,
    mergeTargetOptions,
    mergeTargetResolved,
    mergeTargetName,
    mergeSourceTags,
    mergeValid,
    toggleSelect,
    toggleSelectAll,
    openMergeDialog,
    closeMergeDialog,
    onMergeDialogVisible,
    confirmMerge,
  }
}
