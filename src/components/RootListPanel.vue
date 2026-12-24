<script setup lang="ts">
import { computed, ref } from 'vue'
import {
  Check,
  Folder,
  FolderPlus,
  Pin,
  Search,
  Settings2,
  TriangleAlert,
} from 'lucide-vue-next'

import type { RootInfo } from '../api/types'
import { addingFolder } from '../stores/actions'
import { job } from '../stores/job'
import { library } from '../stores/library'
import {
  cachePercentForRoot,
  duplicateRootPaths,
  isRootPinned,
  rootDisplayName,
  shortRootPath,
  sortedRoots,
} from '../stores/rootPrefs'

const emit = defineEmits<{
  (e: 'select', root: RootInfo): void
  (e: 'add'): void
  (e: 'manage'): void
}>()

const keyword = ref('')

const showSearch = computed(() => sortedRoots.value.length >= 5)
const duplicatePaths = computed(() => duplicateRootPaths(library.roots))

const filteredRoots = computed(() => {
  const query = keyword.value.trim().toLowerCase()
  if (!query) return sortedRoots.value
  return sortedRoots.value.filter((root) => {
    const display = rootDisplayName(root).toLowerCase()
    return (
      display.includes(query) ||
      root.name.toLowerCase().includes(query) ||
      root.path.toLowerCase().includes(query)
    )
  })
})

function rootCountText(root: RootInfo): string {
  if (root.available === false) return '不可用'
  if (job.running?.rootId === root.id && root.imageCount > 0) {
    return `${root.imageCount} 张 · 缓存中 ${cachePercentForRoot(root)}%`
  }
  return `${root.imageCount} 张`
}

function onSearchEnter(): void {
  if (filteredRoots.value.length === 1) emit('select', filteredRoots.value[0]!)
}
</script>

<template>
  <div class="root-panel">
    <button
      type="button"
      class="root-panel-add"
      :disabled="addingFolder"
      @click="emit('add')"
    >
      <FolderPlus :size="15" />
      <span>{{ addingFolder ? '正在添加…' : '添加文件夹' }}</span>
    </button>

    <el-input
      v-if="showSearch"
      v-model="keyword"
      class="root-panel-search"
      size="small"
      placeholder="筛选文件夹"
      clearable
      aria-label="筛选文件夹"
      @keyup.enter="onSearchEnter"
    >
      <template #prefix>
        <el-icon><Search :size="13" /></el-icon>
      </template>
    </el-input>

    <el-scrollbar max-height="280px">
      <div class="root-panel-list" role="listbox" aria-label="文件夹">
        <button
          v-for="root in filteredRoots"
          :key="root.id"
          type="button"
          role="option"
          class="root-panel-item"
          :class="{
            active: root.id === library.activeRootId,
            unavailable: root.available === false,
          }"
          :aria-selected="root.id === library.activeRootId"
          :title="root.path"
          @click="emit('select', root)"
        >
          <component
            :is="root.available === false ? TriangleAlert : Folder"
            :size="15"
            class="root-panel-icon"
          />
          <span class="root-panel-meta">
            <span class="root-panel-name">{{ rootDisplayName(root) }}</span>
            <span v-if="duplicatePaths.has(root.path)" class="root-panel-path">
              {{ shortRootPath(root.path) }}
            </span>
          </span>
          <Pin
            v-if="isRootPinned(root.path)"
            :size="12"
            class="root-panel-pin"
            fill="currentColor"
          />
          <span class="root-panel-count">{{ rootCountText(root) }}</span>
          <Check
            v-if="root.id === library.activeRootId"
            :size="14"
            class="root-panel-check"
          />
        </button>

        <div v-if="filteredRoots.length === 0" class="root-panel-empty">
          {{ sortedRoots.length === 0 ? '还没有添加文件夹' : '没有匹配的文件夹' }}
        </div>
      </div>
    </el-scrollbar>

    <div class="root-panel-foot">
      <button type="button" class="root-panel-manage" @click="emit('manage')">
        <Settings2 :size="14" />
        <span>管理文件夹…</span>
      </button>
    </div>
  </div>
</template>
