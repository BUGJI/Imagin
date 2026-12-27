<script setup lang="ts">
import { Copy, Files, FolderOpen, Info, Link2, Star, Tags, X } from 'lucide-vue-next'

import type { TagInfo } from '../../api/types'
import type { TagReadState } from '../../composables/useLightboxTags'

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
      :content="favorite ? '取消收藏 (S)' : '收藏 (S)'"
      placement="bottom"
      :show-after="250"
    >
      <button
        class="lb-icon-btn fav-btn"
        :class="{ active: favorite }"
        :aria-label="favorite ? '取消收藏' : '收藏'"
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
          aria-label="图片标签"
          title="图片标签"
        >
          <Tags :size="18" />
        </button>
      </template>
      <div class="lb-tag-editor">
        <div class="lb-tag-title">图片标签</div>
        <el-select
          v-model="tagNames"
          multiple
          filterable
          allow-create
          default-first-option
          :reserve-keyword="false"
          :disabled="tagSaving || tagReadState !== 'ready'"
          placeholder="选择或输入标签"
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
          标签读取失败
          <el-button link type="primary" @click="emit('retry-tags')">重试</el-button>
        </p>
        <p v-else-if="tagReadState === 'loading'" class="lb-tag-tip" role="status">正在读取标签…</p>
        <p v-else class="lb-tag-tip">输入新名称后回车创建</p>
      </div>
    </el-popover>
    <el-tooltip content="图片信息 (I)" placement="bottom" :show-after="250">
      <button
        class="lb-icon-btn"
        :class="{ active: infoOpen }"
        aria-label="图片信息"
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
      :content="copied === 'path' ? '已复制路径' : '复制完整路径 (Ctrl+Shift+C)'"
      placement="bottom"
      :show-after="250"
    >
      <button
        class="lb-icon-btn"
        :class="{ copied: copied === 'path' }"
        aria-label="复制完整路径"
        @click="emit('copy-path')"
      >
        <Link2 :size="18" />
      </button>
    </el-tooltip>
    <el-tooltip content="在资源管理器中显示" placement="bottom" :show-after="250">
      <button
        class="lb-icon-btn"
        aria-label="在资源管理器中显示"
        @click="emit('reveal')"
      >
        <FolderOpen :size="18" />
      </button>
    </el-tooltip>
    <el-tooltip content="关闭 (Esc)" placement="bottom" :show-after="250">
      <button class="lb-icon-btn" aria-label="关闭" @click="emit('close')">
        <X :size="20" />
      </button>
    </el-tooltip>
  </div>
</template>
