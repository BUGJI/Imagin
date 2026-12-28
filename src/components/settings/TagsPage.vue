<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ElMessageBox } from 'element-plus'
import { Images, Merge, Pencil, Plus, Tag as TagIcon, Trash2 } from 'lucide-vue-next'

import type { TagInfo } from '../../api/types'
import { useTagMerge } from '../../composables/useTagMerge'
import { t, tp } from '../../i18n'
import { deleteTagAndSync, mergeTagsAndSync, renameTagAndSync } from '../../stores/coordinator'
import { activeRoot, enterTag, exitSpecialView, library } from '../../stores/library'
import { tagsEnabled } from '../../stores/preferences'
import { createTag, tagState } from '../../stores/tags'
import { toast } from '../../stores/toast'
import { NEW_TAG_TARGET, planTagRename } from '../../utils/tagMerge'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'

const emit = defineEmits<{
  (e: 'close'): void
}>()

const rootId = computed(() => library.activeRootId)

watch(tagsEnabled, (value) => {
  if (!value && library.view === 'tag') void exitSpecialView()
})

const newTagName = ref('')
const tagBusy = ref(false)

// ---------- 合并标签 ----------

const {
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
} = useTagMerge(() => library.activeRootId)

async function onConfirmMerge(): Promise<void> {
  const result = await confirmMerge()
  if (!result) return
  toast.success(
    tp('settings.tagsPage.merged', result.sourceCount, { name: result.merged.name }),
  )
}

async function onAddTag(): Promise<void> {
  const rid = rootId.value
  if (rid === null || tagBusy.value) return
  const name = newTagName.value.trim()
  if (!name) return
  tagBusy.value = true
  const tag = await createTag(rid, name)
  tagBusy.value = false
  if (tag) {
    newTagName.value = ''
    toast.success(t('settings.tagsPage.created', { name: tag.name }))
  }
}

async function onRenameTag(tag: TagInfo): Promise<void> {
  const rid = rootId.value
  if (rid === null) return
  let input: string
  try {
    const { value } = await ElMessageBox.prompt(
      t('settings.tagsPage.renameMessage'),
      t('settings.tagsPage.renameTitle'),
      {
        inputValue: tag.name,
        confirmButtonText: t('common.save'),
        cancelButtonText: t('common.cancel'),
        inputValidator: (v: string) => (v && v.trim() ? true : t('settings.tagsPage.nameEmpty')),
      },
    )
    input = value
  } catch {
    return
  }
  const plan = planTagRename(tagState.tags, tag, input)
  if (!plan) return
  if (plan.kind === 'merge') {
    try {
      await ElMessageBox.confirm(
        t('settings.tagsPage.mergeRenameMessage', {
          source: tag.name,
          target: plan.duplicate.name,
        }),
        t('settings.tagsPage.mergeTitle'),
        {
          type: 'warning',
          confirmButtonText: t('settings.tagsPage.mergeConfirm'),
          cancelButtonText: t('common.cancel'),
        },
      )
    } catch {
      return
    }
    const merged = await mergeTagsAndSync(rid, [tag.id], { id: plan.duplicate.id })
    if (!merged) return
    toast.success(tp('settings.tagsPage.merged', 1, { name: merged.name }))
    return
  }
  const updated = await renameTagAndSync(tag.id, plan.name)
  if (!updated) return
  toast.success(t('settings.tagsPage.renamed', { name: updated.name }))
}

async function onDeleteTag(tag: TagInfo): Promise<void> {
  try {
    await ElMessageBox.confirm(
      t('settings.tagsPage.deleteMessage', { name: tag.name }),
      t('settings.tagsPage.deleteTitle'),
      {
        type: 'warning',
        confirmButtonText: t('common.delete'),
        cancelButtonText: t('common.cancel'),
        confirmButtonClass: 'el-button--danger',
      },
    )
  } catch {
    return
  }
  const ok = await deleteTagAndSync(tag.id)
  if (!ok) return
  toast.success(t('settings.tagsPage.deleted', { name: tag.name }))
}

function viewTag(tag: TagInfo): void {
  emit('close')
  void enterTag(tag.id, tag.name)
}
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader :title="t('settings.pages.tags')" :keys="['tagsEnabled']" />

    <SettingCard :title="t('settings.tagsPage.cardTitle')">
      <SettingRow :label="t('settings.tagsPage.enabled')" setting-key="tagsEnabled">
        <el-switch v-model="tagsEnabled" :aria-label="t('settings.tagsPage.enabled')" />
      </SettingRow>

      <template v-if="activeRoot">
        <div class="tag-add-row">
          <el-input
            v-model="newTagName"
            :placeholder="t('settings.tagsPage.placeholder')"
            maxlength="48"
            clearable
            :disabled="!tagsEnabled"
            @keyup.enter="onAddTag"
          >
            <template #prefix>
              <el-icon><TagIcon :size="14" /></el-icon>
            </template>
          </el-input>
          <el-button
            type="primary"
            :loading="tagBusy"
            :disabled="!tagsEnabled || !newTagName.trim()"
            @click="onAddTag"
          >
            <Plus v-if="!tagBusy" :size="14" />
            <span>{{ t('settings.tagsPage.add') }}</span>
          </el-button>
        </div>

        <template v-if="tagState.tags.length">
          <div class="tag-manage-toolbar">
            <el-checkbox
              :model-value="allSelected"
              :indeterminate="someSelected"
              @change="toggleSelectAll"
            >
              {{ t('settings.tagsPage.selectAll') }}
            </el-checkbox>
            <span class="tag-selected-count">
              {{ tp('settings.tagsPage.selectedCount', selectedTags.length) }}
            </span>
            <el-button size="small" :disabled="!selectedTags.length" @click="openMergeDialog">
              <Merge :size="14" />
              <span>{{ t('settings.tagsPage.mergeSelected') }}</span>
            </el-button>
          </div>

          <div class="tag-manage-list">
            <div v-for="tag in tagState.tags" :key="tag.id" class="tag-manage-item">
              <el-checkbox
                class="tag-manage-check"
                :model-value="selectedIds.includes(tag.id)"
                :aria-label="t('settings.tagsPage.selectTag', { name: tag.name })"
                @change="toggleSelect(tag.id, $event)"
              />
              <TagIcon :size="14" class="tag-manage-icon" />
              <span class="tag-manage-name" :title="tag.name">{{ tag.name }}</span>
              <span class="tag-manage-count">{{ tp('common.imageCount', tag.count) }}</span>
              <el-tooltip :content="t('settings.tagsPage.view')" placement="top" :show-after="300">
                <el-button
                  text
                  circle
                  size="small"
                  :aria-label="t('settings.tagsPage.view')"
                  @click="viewTag(tag)"
                >
                  <Images :size="14" />
                </el-button>
              </el-tooltip>
              <el-tooltip :content="t('settings.tagsPage.rename')" placement="top" :show-after="300">
                <el-button
                  text
                  circle
                  size="small"
                  :aria-label="t('settings.tagsPage.rename')"
                  @click="onRenameTag(tag)"
                >
                  <Pencil :size="14" />
                </el-button>
              </el-tooltip>
              <el-tooltip :content="t('settings.tagsPage.delete')" placement="top" :show-after="300">
                <el-button
                  text
                  circle
                  size="small"
                  class="tag-delete-btn"
                  :aria-label="t('settings.tagsPage.delete')"
                  @click="onDeleteTag(tag)"
                >
                  <Trash2 :size="14" />
                </el-button>
              </el-tooltip>
            </div>
          </div>
        </template>
        <div v-else class="tag-empty-block">{{ t('settings.tagsPage.empty') }}</div>
      </template>
      <div v-else class="tag-empty-block">{{ t('settings.tagsPage.needFolder') }}</div>
    </SettingCard>

    <el-dialog
      :model-value="mergeDialogVisible"
      :title="t('settings.tagsPage.mergeTitle')"
      width="460px"
      align-center
      append-to-body
      :close-on-click-modal="!mergeBusy"
      :close-on-press-escape="!mergeBusy"
      :show-close="!mergeBusy"
      @update:model-value="onMergeDialogVisible"
    >
      <div class="tag-merge-section">
        <span class="tag-merge-label">{{ t('settings.tagsPage.mergeSelectedTags') }}</span>
        <div class="tag-merge-chips">
          <el-tag
            v-for="tag in selectedTags"
            :key="tag.id"
            size="small"
            effect="plain"
            :type="tag.id === mergeTargetResolved?.id ? 'success' : 'info'"
          >
            {{ tag.name }}
          </el-tag>
        </div>
      </div>

      <div class="tag-merge-section">
        <span class="tag-merge-label">{{ t('settings.tagsPage.mergeInto') }}</span>
        <el-select
          v-model="mergeTarget"
          class="tag-merge-select"
          :placeholder="t('settings.tagsPage.mergeTargetPlaceholder')"
          :disabled="mergeBusy"
        >
          <el-option
            v-for="tag in mergeTargetOptions"
            :key="tag.id"
            :label="tag.name"
            :value="tag.id"
          />
          <el-option :label="t('settings.tagsPage.mergeNewOption')" :value="NEW_TAG_TARGET" />
        </el-select>
        <el-input
          v-if="mergeTarget === NEW_TAG_TARGET"
          v-model="mergeNewName"
          maxlength="48"
          :placeholder="t('settings.tagsPage.mergeNewPlaceholder')"
          :disabled="mergeBusy"
        />
      </div>

      <p v-if="mergeValid" class="tag-merge-summary">
        {{
          tp('settings.tagsPage.mergeSummary', mergeSourceTags.length, { name: mergeTargetName })
        }}
      </p>
      <p class="dialog-hint">{{ t('settings.tagsPage.mergeNote') }}</p>

      <template #footer>
        <el-button :disabled="mergeBusy" @click="closeMergeDialog">
          {{ t('common.cancel') }}
        </el-button>
        <el-button
          type="primary"
          :loading="mergeBusy"
          :disabled="!mergeValid || mergeBusy"
          @click="onConfirmMerge"
        >
          {{ t('settings.tagsPage.mergeConfirm') }}
        </el-button>
      </template>
    </el-dialog>
  </div>
</template>
