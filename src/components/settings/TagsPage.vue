<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ElMessageBox } from 'element-plus'
import { Images, Pencil, Plus, Tag as TagIcon, Trash2 } from 'lucide-vue-next'

import { t, tp } from '../../i18n'
import { deleteTagAndSync, renameTagAndSync } from '../../stores/coordinator'
import { activeRoot, enterTag, exitSpecialView, library } from '../../stores/library'
import { tagsEnabled } from '../../stores/preferences'
import { createTag, tagState } from '../../stores/tags'
import { toast } from '../../stores/toast'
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

async function onRenameTag(tag: { id: number; name: string }): Promise<void> {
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
    const updated = await renameTagAndSync(tag.id, value)
    if (!updated) return
    toast.success(t('settings.tagsPage.renamed', { name: updated.name }))
  } catch {
    // 用户取消
  }
}

async function onDeleteTag(tag: { id: number; name: string }): Promise<void> {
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

function viewTag(tag: { id: number; name: string }): void {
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

        <div v-if="tagState.tags.length" class="tag-manage-list">
          <div v-for="tag in tagState.tags" :key="tag.id" class="tag-manage-item">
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
        <div v-else class="tag-empty-block">{{ t('settings.tagsPage.empty') }}</div>
      </template>
      <div v-else class="tag-empty-block">{{ t('settings.tagsPage.needFolder') }}</div>
    </SettingCard>
  </div>
</template>
