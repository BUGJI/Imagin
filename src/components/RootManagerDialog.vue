<script setup lang="ts">
import { computed, ref } from 'vue'
import {
  ArrowDown,
  ArrowUp,
  Folder,
  FolderOpen,
  FolderPlus,
  GripVertical,
  Pencil,
  Pin,
  RefreshCcw,
  RefreshCw,
  RotateCcw,
  Trash2,
  TriangleAlert,
} from 'lucide-vue-next'

import type { RootInfo } from '../api/types'
import { t, tp } from '../i18n'
import { addFolderFlow, addingFolder } from '../stores/actions'
import { job } from '../stores/job'
import { library } from '../stores/library'
import {
  openRootFolder,
  promptRenameRoot,
  recheckRootPaths,
  startRootUpdate,
} from '../stores/rootActions'
import {
  canDropRootOn,
  canMoveRoot,
  isRootPinned,
  moveRootByStep,
  moveRootRelative,
  rootDisplayName,
  rootSortMode,
  sortedRoots,
  toggleRootPinned,
  type RootSortMode,
} from '../stores/rootPrefs'
import { toast } from '../stores/toast'

const emit = defineEmits<{
  (e: 'close'): void
  (e: 'remove', root: RootInfo): void
  (e: 'rebuild', root: RootInfo): void
}>()

function sortLabel(mode: RootSortMode): string {
  return t(`rootManager.sort.${mode}`)
}

const manualMode = computed(() => rootSortMode.value === 'manual')
const jobBusy = computed(() => job.running !== null || job.queue.length > 0)

const dragPath = ref<string | null>(null)
const dropTarget = ref<{ path: string; position: 'before' | 'after' } | null>(null)

function onVisible(visible: boolean): void {
  if (!visible) emit('close')
}

function onDragStart(event: DragEvent, root: RootInfo): void {
  if (!manualMode.value) return
  dragPath.value = root.path
  if (event.dataTransfer) {
    event.dataTransfer.effectAllowed = 'move'
    event.dataTransfer.setData('text/plain', root.path)
  }
}

function onDragOver(event: DragEvent, root: RootInfo): void {
  const current = dragPath.value
  if (!current || !canDropRootOn(current, root.path, library.roots)) return
  event.preventDefault()
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'move'
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect()
  const position = event.clientY < rect.top + rect.height / 2 ? 'before' : 'after'
  dropTarget.value = { path: root.path, position }
}

function onDrop(event: DragEvent, root: RootInfo): void {
  const current = dragPath.value
  if (!current) return
  event.preventDefault()
  const position =
    dropTarget.value && dropTarget.value.path === root.path ? dropTarget.value.position : null
  if (position && canDropRootOn(current, root.path, library.roots)) {
    moveRootRelative(current, root.path, position, library.roots)
  }
  dragPath.value = null
  dropTarget.value = null
}

function onDragEnd(): void {
  dragPath.value = null
  dropTarget.value = null
}

function isDragging(root: RootInfo): boolean {
  return dragPath.value === root.path
}

function isDropBefore(root: RootInfo): boolean {
  return dropTarget.value?.path === root.path && dropTarget.value.position === 'before'
}

function isDropAfter(root: RootInfo): boolean {
  return dropTarget.value?.path === root.path && dropTarget.value.position === 'after'
}

function moveStep(root: RootInfo, direction: -1 | 1): void {
  moveRootByStep(root, direction, library.roots)
}

function onTogglePin(root: RootInfo): void {
  const next = toggleRootPinned(root.path)
  toast.info(
    next
      ? t('rootMenu.pinned', { name: rootDisplayName(root) })
      : t('rootMenu.unpinned', { name: rootDisplayName(root) }),
  )
}

function onUpdate(root: RootInfo): void {
  if (root.available === false || job.running?.rootId === root.id) return
  startRootUpdate(root)
}

function onRemove(root: RootInfo): void {
  if (job.running?.rootId === root.id) return
  emit('remove', root)
}
</script>

<template>
  <el-dialog
    :model-value="true"
    :title="t('rootManager.title')"
    width="min(820px, calc(100vw - 48px))"
    top="8vh"
    append-to-body
    class="root-manage-dialog"
    @update:model-value="onVisible"
  >
    <div class="root-manage-intro">
      <p v-if="!manualMode" class="root-manage-hint">
        {{ t('rootManager.currentSort', { sort: sortLabel(rootSortMode) }) }}
        <button type="button" class="root-manage-link" @click="rootSortMode = 'manual'">
          {{ t('rootManager.switchManual') }}
        </button>
      </p>
      <div class="root-manage-tools">
        <el-button size="small" :loading="addingFolder" @click="addFolderFlow()">
          <FolderPlus v-if="!addingFolder" :size="14" />
          <span>{{ t('common.addFolder') }}</span>
        </el-button>
        <el-tooltip
          :content="t('rootManager.recheckTooltip')"
          placement="top"
          :show-after="300"
        >
          <el-button size="small" @click="recheckRootPaths()">
            <RefreshCcw :size="14" />
            <span>{{ t('common.recheckPath') }}</span>
          </el-button>
        </el-tooltip>
      </div>
    </div>

    <div v-if="sortedRoots.length" class="root-manage-list">
      <div
        v-for="root in sortedRoots"
        :key="root.id"
        class="root-manage-item"
        :class="{
          pinned: isRootPinned(root.path),
          unavailable: root.available === false,
          dragging: isDragging(root),
          'drop-before': isDropBefore(root),
          'drop-after': isDropAfter(root),
          'not-manual': !manualMode,
        }"
        :draggable="manualMode"
        @dragstart="onDragStart($event, root)"
        @dragover="onDragOver($event, root)"
        @drop="onDrop($event, root)"
        @dragend="onDragEnd"
      >
        <el-tooltip
          :content="manualMode ? t('rootManager.dragManual') : t('rootManager.dragDisabled')"
          placement="top"
          :show-after="400"
        >
          <span class="root-manage-grip" :class="{ disabled: !manualMode }" aria-hidden="true">
            <GripVertical :size="15" />
          </span>
        </el-tooltip>

        <div class="root-manage-nav">
          <el-tooltip :content="t('rootManager.tools.moveUp')" placement="top" :show-after="300">
            <el-button
              text
              circle
              size="small"
              :disabled="!manualMode || !canMoveRoot(root, -1, library.roots)"
              :aria-label="t('rootManager.aria.moveUp', { name: rootDisplayName(root) })"
              @click="moveStep(root, -1)"
            >
              <ArrowUp :size="14" />
            </el-button>
          </el-tooltip>
          <el-tooltip :content="t('rootManager.tools.moveDown')" placement="top" :show-after="300">
            <el-button
              text
              circle
              size="small"
              :disabled="!manualMode || !canMoveRoot(root, 1, library.roots)"
              :aria-label="t('rootManager.aria.moveDown', { name: rootDisplayName(root) })"
              @click="moveStep(root, 1)"
            >
              <ArrowDown :size="14" />
            </el-button>
          </el-tooltip>
        </div>

        <component
          :is="root.available === false ? TriangleAlert : Folder"
          :size="16"
          class="root-manage-icon"
        />

        <div class="root-manage-meta">
          <div class="root-manage-name-row">
            <Pin
              v-if="isRootPinned(root.path)"
              :size="11"
              class="root-manage-pin"
              fill="currentColor"
            />
            <span class="root-manage-name" :title="rootDisplayName(root)">
              {{ rootDisplayName(root) }}
            </span>
            <span v-if="root.id === library.activeRootId" class="root-manage-badge">
              {{ t('rootManager.current') }}
            </span>
            <span v-if="root.available === false" class="root-manage-badge danger">
              {{ t('common.pathUnavailable') }}
            </span>
          </div>
          <div class="root-manage-sub" :title="root.path">
            <span class="root-manage-path">{{ root.path }}</span>
            <span class="root-manage-count">{{ tp('common.imageCount', root.imageCount) }}</span>
          </div>
        </div>

        <div class="root-manage-actions">
          <el-tooltip
            :content="isRootPinned(root.path) ? t('common.unpin') : t('common.pin')"
            placement="top"
            :show-after="300"
          >
            <el-button
              text
              circle
              size="small"
              class="root-manage-pin-btn"
              :class="{ active: isRootPinned(root.path) }"
              :aria-label="`${isRootPinned(root.path) ? t('common.unpin') : t('common.pin')} ${rootDisplayName(root)}`"
              @click="onTogglePin(root)"
            >
              <Pin :size="14" :fill="isRootPinned(root.path) ? 'currentColor' : 'none'" />
            </el-button>
          </el-tooltip>
          <el-tooltip :content="t('rootManager.tools.rename')" placement="top" :show-after="300">
            <el-button
              text
              circle
              size="small"
              :aria-label="t('rootManager.aria.rename', { name: rootDisplayName(root) })"
              @click="promptRenameRoot(root)"
            >
              <Pencil :size="14" />
            </el-button>
          </el-tooltip>
          <el-tooltip :content="t('common.openInExplorer')" placement="top" :show-after="300">
            <el-button
              text
              circle
              size="small"
              :aria-label="t('rootManager.aria.open', { name: rootDisplayName(root) })"
              @click="openRootFolder(root)"
            >
              <FolderOpen :size="14" />
            </el-button>
          </el-tooltip>
          <el-tooltip :content="t('common.updateIndex')" placement="top" :show-after="300">
            <el-button
              text
              circle
              size="small"
              :disabled="root.available === false || job.running?.rootId === root.id"
              :aria-label="t('rootManager.aria.updateIndex', { name: rootDisplayName(root) })"
              @click="onUpdate(root)"
            >
              <RefreshCw :size="14" />
            </el-button>
          </el-tooltip>
          <el-tooltip :content="t('common.rebuildCache')" placement="top" :show-after="300">
            <el-button
              text
              circle
              size="small"
              :disabled="root.available === false || jobBusy"
              :aria-label="t('rootManager.aria.rebuildCache', { name: rootDisplayName(root) })"
              @click="emit('rebuild', root)"
            >
              <RotateCcw :size="14" />
            </el-button>
          </el-tooltip>
          <el-tooltip :content="t('common.removeFolder')" placement="top" :show-after="300">
            <el-button
              text
              circle
              size="small"
              class="root-manage-remove-btn"
              :disabled="job.running?.rootId === root.id"
              :aria-label="t('rootManager.aria.remove', { name: rootDisplayName(root) })"
              @click="onRemove(root)"
            >
              <Trash2 :size="14" />
            </el-button>
          </el-tooltip>
        </div>
      </div>
    </div>

    <div v-else class="root-manage-empty">
      <p>{{ t('rootManager.empty') }}</p>
      <el-button type="primary" :loading="addingFolder" @click="addFolderFlow()">
        <FolderPlus v-if="!addingFolder" :size="14" />
        <span>{{ t('common.addFolder') }}</span>
      </el-button>
    </div>

    <template #footer>
      <el-button @click="emit('close')">{{ t('common.done') }}</el-button>
    </template>
  </el-dialog>
</template>
