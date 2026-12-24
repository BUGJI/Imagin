<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import type { TreeInstance } from 'element-plus'
import {
  Folder,
  FolderPlus,
  Images,
  Search,
  Settings2,
  Star,
  Tag,
  X,
} from 'lucide-vue-next'

import type { RootInfo } from '../api/types'
import type { SettingsSection } from '../types/settings'
import { addFolderFlow, addingFolder } from '../stores/actions'
import { favorites } from '../stores/favorites'
import { job } from '../stores/job'
import {
  activeRoot,
  enterFavorites,
  enterTag,
  library,
  selectFolder,
  selectRoot,
} from '../stores/library'
import { favoritesEnabled, tagsEnabled } from '../stores/preferences'
import { tagState } from '../stores/tags'

const emit = defineEmits<{
  (e: 'open-settings', section?: SettingsSection): void
  (e: 'remove', root: RootInfo): void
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
    label: '全部图片',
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

  const collator = new Intl.Collator('zh-Hans-CN', { numeric: true, sensitivity: 'base' })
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

function cachePercent(root: RootInfo): number {
  if (root.imageCount <= 0) return 0
  // 生成阶段不刷新根目录统计：在扫描阶段已缓存的基数上叠加本次任务成功数
  const progress = job.running?.rootId === root.id ? job.progress : null
  const extra = progress?.phase === 'thumb' ? progress.succeeded : 0
  return Math.min(100, Math.round(((root.thumbCount + extra) / root.imageCount) * 100))
}

function onRemove(event: MouseEvent, root: RootInfo): void {
  event.stopPropagation()
  emit('remove', root)
}
</script>

<template>
  <aside class="sidebar">
    <div class="brand">
      <div class="brand-logo" aria-hidden="true">
        <svg
          viewBox="0 0 24 24"
          width="20"
          height="20"
          fill="none"
          stroke="currentColor"
          stroke-width="1.5"
          stroke-linecap="round"
          stroke-linejoin="round"
        >
          <rect x="3" y="4" width="18" height="16" rx="3" />
          <circle cx="8.5" cy="9.5" r="1.25" fill="currentColor" stroke="none" />
          <path d="m4 16.5 4.5-4.5 3.5 3.5 3-3L20 17" />
        </svg>
      </div>
      <div class="brand-text">
        <span class="brand-name">Imagin</span>
        <span class="brand-sub">图片浏览器</span>
      </div>
    </div>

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
        <span class="special-label">收藏</span>
        <span class="special-count">{{ favorites.items.length }}</span>
      </button>

      <template v-if="tagsEnabled">
        <div class="side-head tags-head">
          <span>标签</span>
          <el-tooltip content="管理标签" placement="right" :show-after="300">
            <el-button
              text
              circle
              size="small"
              aria-label="管理标签"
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
          <div v-if="!tagState.tags.length" class="tag-empty">暂无标签</div>
        </div>
      </template>
    </div>

    <div v-if="activeRoot" class="side-section dirs-section">
      <div class="side-head">
        <span>目录</span>
        <span class="side-head-meta">{{ library.folders.length }} 个</span>
      </div>
      <el-input
        v-model="filterText"
        class="dir-filter"
        size="small"
        placeholder="筛选目录"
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
          empty-text="暂无子目录"
          @node-click="onFolderClick"
          @node-expand="onNodeExpand"
          @node-collapse="onNodeCollapse"
        >
          <template #default="{ data }">
            <span class="tree-node">
              <component :is="data.rel === '' ? Images : Folder" :size="14" class="tree-node-icon" />
              <span class="tree-node-label" :title="data.rel || '全部图片'">{{ data.label }}</span>
              <span class="tree-node-count">{{ data.count }}</span>
            </span>
          </template>
        </el-tree>
      </div>
    </div>
    <div v-else class="side-section dirs-section dirs-empty">
      <span>添加文件夹后可按目录筛选图片</span>
    </div>

    <div class="side-section roots-section">
      <div class="side-head">
        <span>文件夹</span>
        <el-tooltip content="添加文件夹" placement="right" :show-after="300">
          <el-button
            text
            circle
            size="small"
            :disabled="addingFolder"
            aria-label="添加文件夹"
            @click="addFolderFlow()"
          >
            <FolderPlus :size="15" />
          </el-button>
        </el-tooltip>
      </div>

      <div class="root-list">
        <div
          v-for="root in library.roots"
          :key="root.id"
          class="root-item"
          :class="{ active: root.id === library.activeRootId }"
        >
          <button
            type="button"
            class="root-main"
            :title="root.path"
            :aria-current="root.id === library.activeRootId ? 'true' : undefined"
            @click="selectRoot(root.id)"
          >
            <Folder :size="17" class="root-icon" />
            <span class="root-meta">
              <span class="root-name">{{ root.name }}</span>
              <span class="root-count">
                {{ root.imageCount }} 张<template v-if="job.running?.rootId === root.id && root.imageCount > 0"> · 缓存中 {{ cachePercent(root) }}%</template>
              </span>
            </span>
          </button>
          <el-tooltip
            :content="job.running?.rootId === root.id ? '缓存任务进行中' : '移除文件夹'"
            placement="right"
            :show-after="300"
          >
            <el-button
              class="root-remove"
              text
              circle
              size="small"
              :disabled="job.running?.rootId === root.id"
              :aria-label="`移除 ${root.name}`"
              @click="onRemove($event, root)"
            >
              <X :size="14" />
            </el-button>
          </el-tooltip>
          <div
            v-if="job.running?.rootId === root.id && root.imageCount > 0"
            class="root-progress"
            aria-hidden="true"
          >
            <i :style="{ width: `${cachePercent(root)}%` }"></i>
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
          <span>添加第一个文件夹</span>
        </el-button>
      </div>
    </div>
  </aside>
</template>
