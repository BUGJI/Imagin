<script setup lang="ts">
import { Copy, Files, FolderOpen, Info, Link2, Star, Tags, X } from 'lucide-vue-next'

import type { TagInfo } from '../../api/types'
import type { TagReadState } from '../../composables/useLightboxTags'
import { t } from '../../i18n'

defineProps<{
  favorite: boolean
  favoritesEnabled: boolean
  tagsEnabled: boolean
  tagOptions: TagInfo[]
  tagReadState: TagReadState
  tagSaving: boolean
  copied: '' | 'file' | 'content' | 'path'
  copying: boolean
  copyMode: 'file' | 'content'
  copyModeLabel: string
  copyTooltip: string
}>()

const emit = defineEmits<{
  (e: 'toggle-favorite'): void
  (e: 'save-tags'): void
  (e: 'retry-tags'): void
  (e: 'copy-current'): void
  (e: 'copy-path'): void
  (e: 'reveal'): void
  (e: 'close'): void
}>()

const tagNames = defineModel<string[]>('tagNames', { required: true })
const tagPickerOpen = defineModel<boolean>('tagPickerOpen', { default: false })
const infoOpen = defineModel<boolean>('infoOpen', { required: true })
</script>

<template>
  <div class="lb-top-actions">
    <el-tooltip
      v-if="favoritesEnabled"
      :content="
        favorite
          ? t('lightboxToolbar.favoriteRemoveTooltip')
          : t('lightboxToolbar.favoriteAddTooltip')
      "
      placement="bottom"
      :show-after="250"
    >
      <button
        class="lb-icon-btn fav-btn"
        :class="{ active: favorite }"
        :aria-label="favorite ? t('common.favoriteRemove') : t('common.favoriteAdd')"
        :aria-pressed="favorite"
        @click="emit('toggle-favorite')"
      >
        <Star :size="18" :fill="favorite ? 'currentColor' : 'none'" />
      </button>
    </el-tooltip>
    <el-popover
      v-if="tagsEnabled"
      v-model:visible="tagPickerOpen"
      placement="bottom-end"
      :width="290"
      trigger="click"
      popper-class="lb-tag-popper"
    >
      <template #reference>
        <button
          class="lb-icon-btn"
          :class="{ active: tagNames.length > 0 }"
          :aria-label="t('lightboxToolbar.tagsAria')"
          :title="t('lightboxToolbar.tagsAria')"
        >
          <Tags :size="18" />
        </button>
      </template>
      <div class="lb-tag-editor">
        <div class="lb-tag-title">{{ t('lightboxToolbar.tagsAria') }}</div>
        <el-select
          v-model="tagNames"
          multiple
          filterable
          allow-create
          default-first-option
          :reserve-keyword="false"
          :disabled="tagSaving || tagReadState !== 'ready'"
          :placeholder="t('lightboxToolbar.tagsPlaceholder')"
          class="lb-tag-select"
          @change="emit('save-tags')"
        >
          <el-option
            v-for="tag in tagOptions"
            :key="tag.id"
            :label="tag.name"
            :value="tag.name"
          />
        </el-select>
        <p v-if="tagReadState === 'error'" class="lb-tag-tip" role="alert">
          {{ t('lightboxToolbar.tagsLoadFailed') }}
          <el-button link type="primary" @click="emit('retry-tags')">
            {{ t('common.retry') }}
          </el-button>
        </p>
        <p v-else-if="tagReadState === 'loading'" class="lb-tag-tip" role="status">
          {{ t('lightboxToolbar.tagsLoading') }}
        </p>
        <p v-else class="lb-tag-tip">{{ t('lightboxToolbar.tagsHint') }}</p>
      </div>
    </el-popover>
    <el-tooltip :content="t('lightboxToolbar.infoTooltip')" placement="bottom" :show-after="250">
      <button
        class="lb-icon-btn"
        :class="{ active: infoOpen }"
        :aria-label="t('lightboxToolbar.infoAria')"
        @click="infoOpen = !infoOpen"
      >
        <Info :size="19" />
      </button>
    </el-tooltip>
    <el-tooltip :content="copyTooltip" placement="bottom" :show-after="250">
      <button
        class="lb-icon-btn"
        :class="{ copied: copied === 'file' || copied === 'content' }"
        :aria-label="copyModeLabel"
        :aria-busy="copying"
        :disabled="copying"
        @click="emit('copy-current')"
      >
        <component :is="copyMode === 'content' ? Copy : Files" :size="18" />
      </button>
    </el-tooltip>
    <el-tooltip
      :content="
        copied === 'path'
          ? t('lightboxToolbar.pathCopied')
          : t('lightboxToolbar.copyPathTooltip')
      "
      placement="bottom"
      :show-after="250"
    >
      <button
        class="lb-icon-btn"
        :class="{ copied: copied === 'path' }"
        :aria-label="t('common.copyFullPath')"
        @click="emit('copy-path')"
      >
        <Link2 :size="18" />
      </button>
    </el-tooltip>
    <el-tooltip :content="t('common.revealInExplorer')" placement="bottom" :show-after="250">
      <button
        class="lb-icon-btn"
        :aria-label="t('common.revealInExplorer')"
        @click="emit('reveal')"
      >
        <FolderOpen :size="18" />
      </button>
    </el-tooltip>
    <el-tooltip :content="t('lightboxToolbar.closeTooltip')" placement="bottom" :show-after="250">
      <button class="lb-icon-btn" :aria-label="t('common.close')" @click="emit('close')">
        <X :size="20" />
      </button>
    </el-tooltip>
  </div>
</template>
