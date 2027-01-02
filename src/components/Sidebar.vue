<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import type { TreeInstance } from 'element-plus'
import {
  ChevronDown,
  Folder,
  FolderPlus,
  Images,
  MoreHorizontal,
  Pin,
  Search,
  Settings2,
  Star,
  Tag,
  TriangleAlert,
} from 'lucide-vue-next'

import type { RootInfo } from '../api/types'
import type { SettingsSection } from '../types/settings'
import { getCurrentLocale, t, tp } from '../i18n'
import RootContextMenu from './RootContextMenu.vue'
import RootListPanel from './RootListPanel.vue'
import { addFolderFlow, addingFolder } from '../stores/actions'
import { favorites } from '../stores/favorites'
import { blockingJob } from '../stores/job'
import {
  activeRoot,
  enterFavorites,
  enterTag,
  library,
  selectFolder,
  selectRoot,
} from '../stores/library'
import { favoritesEnabled, tagsEnabled } from '../stores/preferences'
import { rootManagerOpen } from '../stores/rootManager'
import {
  cachePercentForRoot,
  duplicateRootPaths,
  folderAutoCollapseCount,
  folderSectionMode,
  folderSectionVisible,
  isRootPinned,
  rootDisplayName,
  shortRootPath,
  sortedRoots,
} from '../stores/rootPrefs'
import { tagState } from '../stores/tags'

const emit = defineEmits<{
  (e: 'open-settings', section?: SettingsSection): void
  (e: 'remove', root: RootInfo): void
  (e: 'rebuild', root: RootInfo): void
}>()

interface FolderNode {
  rel: string
  label: string
  count: number
  children: FolderNode[]
}

const EXPANDED_STORAGE_KEY = 'imagin.dirExpanded'

const treeRef = ref<TreeInstance | null>(null)
const filterText = ref('')
let filterTimer = 0

function readExpandedMap(): Record<string, string[]> {
  try {
    const data = JSON.parse(localStorage.getItem(EXPANDED_STORAGE_KEY) || '{}')
    return data && typeof data === 'object' ? data : {}
  } catch {
    return {}
  }
}

function loadExpandedKeys(): string[] {
  const id = library.activeRootId
  if (id === null) return []
  const saved = readExpandedMap()[String(id)]
  return Array.isArray(saved) ? saved.filter((k) => typeof k === 'string') : []
}

function persistExpandedKeys(): void {
  const id = library.activeRootId
  if (id === null) return
  try {
    const data = readExpandedMap()
    data[String(id)] = expandedKeys.value
    localStorage.setItem(EXPANDED_STORAGE_KEY, JSON.stringify(data))
  } catch {
    // localStorage 不可用时忽略
  }
}

const expandedKeys = ref<string[]>(loadExpandedKeys())

function onNodeExpand(data: FolderNode): void {
  // 搜索态的临时展开不写入持久化
  if (filterText.value.trim()) return
  if (!expandedKeys.value.includes(data.rel)) {
    expandedKeys.value = [...expandedKeys.value, data.rel]
    persistExpandedKeys()
  }
}

function onNodeCollapse(data: FolderNode): void {
  if (filterText.value.trim()) return
  if (!expandedKeys.value.includes(data.rel)) return
  expandedKeys.value = expandedKeys.value.filter((key) => key !== data.rel)
  persistExpandedKeys()
}

const folderTree = computed<FolderNode[]>(() => {
  const rootNode: FolderNode = {
    rel: '',
    label: t('sidebar.allImages'),
    count: activeRoot.value?.imageCount ?? 0,
    children: [],
  }
  const map = new Map<string, FolderNode>([['', rootNode]])

  for (const folder of library.folders) {
    const parts = folder.rel.split('/')
    let parent = rootNode
    for (let i = 0; i < parts.length; i++) {
      const rel = parts.slice(0, i + 1).join('/')
      let node = map.get(rel)
      if (!node) {
        node = { rel, label: parts[i]!, count: 0, children: [] }
        map.set(rel, node)
        parent.children.push(node)
      }
      if (i === parts.length - 1) node.count = folder.count
      parent = node
    }
  }

  const collator = new Intl.Collator(getCurrentLocale(), { numeric: true, sensitivity: 'base' })
  const sortNodes = (nodes: FolderNode[]): void => {
    nodes.sort((a, b) => collator.compare(a.label, b.label))
    for (const node of nodes) sortNodes(node.children)
  }
  sortNodes(rootNode.children)
  return [rootNode]
})

watch(
  () => library.activeRootId,
  () => {
    window.clearTimeout(filterTimer)
    filterText.value = ''
    expandedKeys.value = loadExpandedKeys()
  },
)

// 目录树筛选：输入即时回显，200ms 防抖后再过滤（对齐 image_browser）
watch(filterText, (value) => {
  window.clearTimeout(filterTimer)
  filterTimer = window.setTimeout(() => {
    treeRef.value?.filter(value.trim())
  }, 200)
})

// 目录数据异步到达后恢复持久化的展开状态（default-expanded-keys 仅初始生效）
watch(
  () => library.folders,
  async () => {
    await nextTick()
    for (const rel of expandedKeys.value) {
      try {
        treeRef.value?.getNode(rel)?.expand()
      } catch {
        // 节点可能不存在（目录被删），忽略
      }
    }
  },
)

onBeforeUnmount(() => {
  window.clearTimeout(filterTimer)
})

const treeCurrentKey = computed(() =>
  library.view === 'folder' ? library.folder : '__special__',
)

watch(
  () => [library.folder, library.folders, library.activeRootId, library.view] as const,
  async () => {
    await nextTick()
    treeRef.value?.setCurrentKey(treeCurrentKey.value)
  },
)

function filterFolder(value: string, data: Record<string, unknown>): boolean {
  if (!value) return true
  const needle = value.toLowerCase()
  const label = typeof data.label === 'string' ? data.label : ''
  const rel = typeof data.rel === 'string' ? data.rel : ''
  return label.toLowerCase().includes(needle) || rel.toLowerCase().includes(needle)
}

function onFolderClick(data: FolderNode): void {
  void selectFolder(data.rel)
}

// ---------- 根目录（文件夹）区 ----------

const rootDropdownOpen = ref(false)
const rootMenu = ref<{ x: number; y: number; root: RootInfo } | null>(null)

const duplicatePaths = computed(() => duplicateRootPaths(library.roots))

/** 当前是否以“仅当前文件夹 + 下拉”的方式显示文件夹区 */
const rootListCollapsed = computed(() => {
  if (folderSectionMode.value === 'dropdown') return true
  if (folderSectionMode.value === 'auto') {
    return library.roots.length > folderAutoCollapseCount.value
  }
  return false
})

const activeRootCaching = computed(
  () => !!activeRoot.value && blockingJob.value?.rootId === activeRoot.value.id && activeRoot.value.imageCount > 0,
)

const activeRootPercent = computed(() =>
  activeRoot.value ? cachePercentForRoot(activeRoot.value) : 0,
)

function openRootMenu(event: MouseEvent, root: RootInfo): void {
  rootMenu.value = { x: event.clientX, y: event.clientY, root }
}

function openRootMenuFromButton(event: MouseEvent, root: RootInfo): void {
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect()
  rootMenu.value = { x: rect.left, y: rect.bottom + 4, root }
}

function onRootSelectFromPanel(root: RootInfo): void {
  rootDropdownOpen.value = false
  void selectRoot(root.id)
}

function onPanelAdd(): void {
  rootDropdownOpen.value = false
  void addFolderFlow()
}

function onPanelManage(): void {
  rootDropdownOpen.value = false
  rootManagerOpen.value = true
}

watch(folderSectionVisible, (visible) => {
  if (visible) return
  rootDropdownOpen.value = false
  rootMenu.value = null
})
</script>

<template>
  <aside class="sidebar">
    <div
      v-if="activeRoot && (favoritesEnabled || tagsEnabled)"
      class="side-section special-section"
    >
      <button
        v-if="favoritesEnabled"
        type="button"
        class="special-item"
        :class="{ active: library.view === 'favorites' }"
        @click="enterFavorites()"
      >
        <Star
          :size="15"
          class="special-icon fav"
          :fill="library.view === 'favorites' ? 'currentColor' : 'none'"
        />
        <span class="special-label">{{ t('sidebar.favorites') }}</span>
        <span class="special-count">{{ favorites.items.length }}</span>
      </button>

      <template v-if="tagsEnabled">
        <div class="side-head tags-head">
          <span>{{ t('sidebar.tags') }}</span>
          <el-tooltip :content="t('common.manageTags')" placement="right" :show-after="300">
            <el-button
              text
              circle
              size="small"
              :aria-label="t('common.manageTags')"
              @click="emit('open-settings', 'tags')"
            >
              <Settings2 :size="14" />
            </el-button>
          </el-tooltip>
        </div>
        <div class="tag-list">
          <button
            v-for="tag in tagState.tags"
            :key="tag.id"
            type="button"
            class="special-item tag-item"
            :class="{
              active: library.view === 'tag' && library.activeTagId === tag.id,
            }"
            @click="enterTag(tag.id, tag.name)"
          >
            <Tag :size="14" class="special-icon" />
            <span class="special-label" :title="tag.name">{{ tag.name }}</span>
            <span class="special-count">{{ tag.count }}</span>
          </button>
          <div v-if="!tagState.tags.length" class="tag-empty">{{ t('sidebar.noTags') }}</div>
        </div>
      </template>
    </div>

    <div v-if="activeRoot" class="side-section dirs-section">
      <div class="side-head">
        <span>{{ t('sidebar.directories') }}</span>
        <span class="side-head-meta">{{ tp('sidebar.folderCount', library.folders.length) }}</span>
      </div>
      <el-input
        v-model="filterText"
        class="dir-filter"
        size="small"
        :placeholder="t('sidebar.filterDirs')"
        clearable
      >
        <template #prefix>
          <el-icon><Search :size="13" /></el-icon>
        </template>
      </el-input>
      <div class="dir-tree-wrap">
        <el-tree
          ref="treeRef"
          :key="library.activeRootId ?? 0"
          :data="folderTree"
          node-key="rel"
          :props="{ label: 'label', children: 'children' }"
          :current-node-key="treeCurrentKey"
          :default-expanded-keys="expandedKeys"
          :expand-on-click-node="false"
          :filter-node-method="filterFolder"
          highlight-current
          :empty-text="t('sidebar.noSubdirs')"
          @node-click="onFolderClick"
          @node-expand="onNodeExpand"
          @node-collapse="onNodeCollapse"
        >
          <template #default="{ data }">
            <span class="tree-node">
              <component :is="data.rel === '' ? Images : Folder" :size="14" class="tree-node-icon" />
              <span class="tree-node-label" :title="data.rel || t('sidebar.allImages')">{{ data.label }}</span>
              <span class="tree-node-count">{{ data.count }}</span>
            </span>
          </template>
        </el-tree>
      </div>
    </div>
    <div v-else class="side-section dirs-section dirs-empty">
      <span>{{ t('sidebar.noDirs') }}</span>
    </div>

    <div v-if="folderSectionVisible" class="side-section roots-section">
      <div class="side-head">
        <span>{{ t('sidebar.folders') }}</span>
        <div class="side-head-actions">
          <span class="side-head-meta">{{ tp('sidebar.folderCount', library.roots.length) }}</span>
          <el-tooltip :content="t('common.manageFolders')" placement="right" :show-after="300">
            <el-button
              text
              circle
              size="small"
              :aria-label="t('common.manageFolders')"
              @click="rootManagerOpen = true"
            >
              <Settings2 :size="14" />
            </el-button>
          </el-tooltip>
          <el-tooltip :content="t('common.addFolder')" placement="right" :show-after="300">
            <el-button
              text
              circle
              size="small"
              :disabled="addingFolder"
              :aria-label="t('common.addFolder')"
              @click="addFolderFlow()"
            >
              <FolderPlus :size="15" />
            </el-button>
          </el-tooltip>
        </div>
      </div>

      <template v-if="rootListCollapsed && activeRoot">
        <el-popover
          v-model:visible="rootDropdownOpen"
          placement="top-start"
          :width="288"
          trigger="click"
          popper-class="root-popper"
          :show-arrow="false"
          :offset="8"
        >
          <template #reference>
            <div class="root-trigger-wrap" :class="{ unavailable: activeRoot.available === false }">
              <button
                type="button"
                class="root-trigger"
                :title="activeRoot.path"
                :aria-expanded="rootDropdownOpen"
                aria-haspopup="listbox"
              >
                <component
                  :is="activeRoot.available === false ? TriangleAlert : Folder"
                  :size="17"
                  class="root-icon"
                />
                <span class="root-meta">
                  <span class="root-name-row">
                    <Pin
                      v-if="isRootPinned(activeRoot.path)"
                      :size="11"
                      class="root-pin"
                      fill="currentColor"
                    />
                    <span class="root-name">{{ rootDisplayName(activeRoot) }}</span>
                    <ChevronDown
                      :size="14"
                      class="root-trigger-chevron"
                      :class="{ open: rootDropdownOpen }"
                    />
                  </span>
                  <span
                    class="root-count"
                    :class="{ danger: activeRoot.available === false }"
                  >
                    <template v-if="activeRoot.available === false">
                      <TriangleAlert :size="11" class="root-warn" />
                      <span>{{ t('common.pathUnavailable') }}</span>
                    </template>
                    <template v-else>
                      {{ tp('common.imageCount', activeRoot.imageCount) }}<template v-if="activeRootCaching"> · {{ t('common.cachingPercent', { percent: activeRootPercent }) }}</template>
                    </template>
                  </span>
                </span>
              </button>
              <div
                v-if="activeRootCaching"
                class="root-progress"
                aria-hidden="true"
              >
                <i :style="{ width: `${activeRootPercent}%` }"></i>
              </div>
            </div>
          </template>
          <RootListPanel
            @select="onRootSelectFromPanel"
            @add="onPanelAdd"
            @manage="onPanelManage"
          />
        </el-popover>
      </template>

      <div v-else class="root-list">
        <div
          v-for="root in sortedRoots"
          :key="root.id"
          class="root-item"
          :class="{
            active: root.id === library.activeRootId,
            unavailable: root.available === false,
          }"
          @contextmenu.prevent="openRootMenu($event, root)"
        >
          <button
            type="button"
            class="root-main"
            :title="root.path"
            :aria-current="root.id === library.activeRootId ? 'true' : undefined"
            @click="selectRoot(root.id)"
          >
            <component
              :is="root.available === false ? TriangleAlert : Folder"
              :size="17"
              class="root-icon"
            />
            <span class="root-meta">
              <span class="root-name-row">
                <Pin
                  v-if="isRootPinned(root.path)"
                  :size="11"
                  class="root-pin"
                  fill="currentColor"
                />
                <span class="root-name">{{ rootDisplayName(root) }}</span>
              </span>
              <span class="root-count" :class="{ danger: root.available === false }">
                <template v-if="root.available === false">
                  <TriangleAlert :size="11" class="root-warn" />
                  <span>{{ t('common.pathUnavailable') }}</span>
                </template>
                <template v-else>
                  {{ tp('common.imageCount', root.imageCount) }}<template v-if="blockingJob?.rootId === root.id && root.imageCount > 0"> · {{ t('common.cachingPercent', { percent: cachePercentForRoot(root) }) }}</template>
                </template>
                <template v-if="duplicatePaths.has(root.path)">
                  <span class="root-path-hint"> · {{ shortRootPath(root.path) }}</span>
                </template>
              </span>
            </span>
          </button>
          <el-tooltip :content="t('sidebar.moreActions')" placement="right" :show-after="300">
            <el-button
              class="root-more"
              text
              circle
              size="small"
              :aria-label="t('sidebar.rootMoreAria', { name: rootDisplayName(root) })"
              @click.stop="openRootMenuFromButton($event, root)"
            >
              <MoreHorizontal :size="15" />
            </el-button>
          </el-tooltip>
          <div
            v-if="blockingJob?.rootId === root.id && root.imageCount > 0"
            class="root-progress"
            aria-hidden="true"
          >
            <i :style="{ width: `${cachePercentForRoot(root)}%` }"></i>
          </div>
        </div>

        <el-button
          v-if="library.roots.length === 0"
          class="side-add-empty"
          dashed
          :loading="addingFolder"
          @click="addFolderFlow()"
        >
          <FolderPlus v-if="!addingFolder" :size="16" />
          <span>{{ t('sidebar.addFirstFolder') }}</span>
        </el-button>
      </div>
    </div>

    <RootContextMenu
      v-if="rootMenu"
      :x="rootMenu.x"
      :y="rootMenu.y"
      :root="rootMenu.root"
      @close="rootMenu = null"
      @remove="emit('remove', $event)"
      @rebuild="emit('rebuild', $event)"
    />
  </aside>
</template>
