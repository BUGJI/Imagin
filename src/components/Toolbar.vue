<script setup lang="ts">
import { computed, ref, type Component } from 'vue'
import type { InputInstance } from 'element-plus'
import {
  ArrowLeft,
  Bell,
  ChevronDown,
  CircleAlert,
  CircleCheck,
  Grid3x3,
  Image as ImageIcon,
  Info,
  LayoutGrid,
  Moon,
  PanelLeftClose,
  PanelLeftOpen,
  Search,
  Settings,
  Sun,
} from 'lucide-vue-next'

import type { RootInfo } from '../api/types'
import RootListPanel from './RootListPanel.vue'
import { addFolderFlow } from '../stores/actions'
import type { NoticeKind } from '../stores/notifications'
import {
  notices,
  clearNotices,
  setNoticePanelOpen,
  unreadCount,
} from '../stores/notifications'
import {
  activeRoot,
  applySearch,
  clearSearch,
  exitSpecialView,
  library,
  searchText,
  selectRoot,
} from '../stores/library'
import { ZOOM_MIN, itemZoom, viewMode, zoomMax } from '../stores/preferences'
import { rootManagerOpen } from '../stores/rootManager'
import { rootDisplayName } from '../stores/rootPrefs'
import { darkDefaultBlack, theme, toggleTheme } from '../stores/theme'

defineProps<{ sidebarCollapsed: boolean }>()
const emit = defineEmits<{
  (e: 'toggle-sidebar'): void
  (e: 'open-settings'): void
}>()

const searchRef = ref<InputInstance | null>(null)
const rootSwitcherOpen = ref(false)

const heading = computed(() => {
  if (library.view === 'favorites') return '收藏'
  if (library.view === 'tag') return `标签 · ${library.activeTagName}`
  if (library.query) return '搜索结果'
  return activeRoot.value ? rootDisplayName(activeRoot.value) : 'Imagin'
})

const totalText = computed(() => {
  const root = activeRoot.value
  if (!root) return ''
  const name = rootDisplayName(root)
  if (library.view === 'favorites') {
    return `${name} · ${library.total} 张收藏`
  }
  if (library.view === 'tag') {
    return `${name} · ${library.total} 张图片`
  }
  const count = library.query ? `${library.total} 个搜索结果` : `${library.total} 张图片`
  const folderText = !library.query && library.folder ? ` · ${library.folder}` : ''
  return `${count}${folderText}`
})

/** 标题可点击切换文件夹：仅在普通目录视图（未搜索）且有当前文件夹时启用 */
const canSwitchRoot = computed(
  () => library.view === 'folder' && !library.query && activeRoot.value !== null,
)

function onRootSelect(root: RootInfo): void {
  rootSwitcherOpen.value = false
  void selectRoot(root.id)
}

function onRootAdd(): void {
  rootSwitcherOpen.value = false
  void addFolderFlow()
}

function onRootManage(): void {
  rootSwitcherOpen.value = false
  rootManagerOpen.value = true
}

function onSearchInput(value: string): void {
  if (!value) clearSearch()
}

function onSearchKeydown(event: Event | KeyboardEvent): void {
  if (!(event instanceof KeyboardEvent) || event.isComposing || event.keyCode === 229) return
  if (event.key === 'Enter') {
    applySearch()
    return
  }
  if (event.key !== 'Escape') return
  if (searchText.value || library.query) {
    clearSearch()
  } else {
    searchRef.value?.blur()
  }
}

function focusSearch(): void {
  searchRef.value?.focus()
  searchRef.value?.select()
}

const themeToggleTitle = computed(() => {
  if (theme.value !== 'light') return '切换到亮色'
  return darkDefaultBlack.value ? '切换到纯黑' : '切换到暗色'
})

const themeIcon = computed<Component>(() => {
  if (theme.value === 'light') return Sun
  return Moon
})

function noticeIcon(kind: NoticeKind): Component {
  if (kind === 'success') return CircleCheck
  if (kind === 'error') return CircleAlert
  return Info
}

function formatNoticeTime(ts: number): string {
  const d = new Date(ts)
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`
}

defineExpose({ focusSearch })
</script>

<template>
  <header class="toolbar">
    <div class="tb-row">
      <div class="tb-left">
        <el-tooltip :content="sidebarCollapsed ? '展开侧栏' : '收起侧栏'" placement="bottom" :show-after="250">
          <el-button
            text
            circle
            class="tb-icon-btn"
            :aria-label="sidebarCollapsed ? '展开侧栏' : '收起侧栏'"
            @click="emit('toggle-sidebar')"
          >
            <component :is="sidebarCollapsed ? PanelLeftOpen : PanelLeftClose" :size="17" />
          </el-button>
        </el-tooltip>
        <el-button
          v-if="library.view !== 'folder'"
          text
          size="small"
          class="tb-back-btn"
          @click="exitSpecialView"
        >
          <ArrowLeft :size="15" />
          <span>返回目录</span>
        </el-button>
        <div class="tb-title">
          <el-popover
            v-if="canSwitchRoot && activeRoot"
            v-model:visible="rootSwitcherOpen"
            placement="bottom-start"
            :width="288"
            trigger="click"
            popper-class="root-popper"
            :show-arrow="false"
            :offset="8"
          >
            <template #reference>
              <button
                type="button"
                class="tb-root-trigger"
                :class="{ open: rootSwitcherOpen }"
                :title="`${activeRoot.path} · 点击切换文件夹`"
                :aria-expanded="rootSwitcherOpen"
                aria-haspopup="listbox"
                aria-label="切换文件夹"
              >
                <h1>{{ heading }}</h1>
                <ChevronDown :size="15" class="tb-root-chevron" />
              </button>
            </template>
            <RootListPanel
              @select="onRootSelect"
              @add="onRootAdd"
              @manage="onRootManage"
            />
          </el-popover>
          <h1 v-else :title="library.view === 'folder' ? activeRoot?.path : heading">{{ heading }}</h1>
          <span v-if="activeRoot" class="tb-meta" :title="totalText">{{ totalText }}</span>
        </div>
      </div>

      <div class="tb-actions">
        <el-input
          ref="searchRef"
          v-model="searchText"
          class="search-box"
          :disabled="!activeRoot"
          placeholder="搜索文件名"
          aria-label="搜索文件名"
          title="支持 * 和 ? 通配符"
          clearable
          @input="onSearchInput"
          @clear="clearSearch"
          @keydown="onSearchKeydown"
        >
          <template #prefix>
            <el-icon><Search :size="15" /></el-icon>
          </template>
        </el-input>

        <div class="view-toggle" role="group" aria-label="视图模式">
          <el-tooltip content="瀑布流" placement="bottom" :show-after="250">
            <el-button
              circle
              class="tb-icon-btn"
              :class="{ active: viewMode === 'masonry' }"
              :aria-pressed="viewMode === 'masonry'"
              aria-label="瀑布流"
              @click="viewMode = 'masonry'"
            >
              <LayoutGrid :size="16" />
            </el-button>
          </el-tooltip>
          <el-tooltip content="网格" placement="bottom" :show-after="250">
            <el-button
              circle
              class="tb-icon-btn"
              :class="{ active: viewMode === 'grid' }"
              :aria-pressed="viewMode === 'grid'"
              aria-label="网格"
              @click="viewMode = 'grid'"
            >
              <Grid3x3 :size="16" />
            </el-button>
          </el-tooltip>
        </div>

        <div class="size-slider" title="调整卡片缩放">
          <el-tooltip content="缩放：值越大图片越小" placement="bottom" :show-after="200">
            <el-icon class="size-slider-icon"><ImageIcon :size="14" /></el-icon>
          </el-tooltip>
          <el-slider
            v-model="itemZoom"
            :min="ZOOM_MIN"
            :max="zoomMax"
            :step="0.1"
            :show-tooltip="false"
            size="small"
            aria-label="卡片缩放"
          />
        </div>

        <el-popover
          placement="bottom-end"
          :width="368"
          trigger="click"
          @show="setNoticePanelOpen(true)"
          @hide="setNoticePanelOpen(false)"
        >
          <template #reference>
            <el-badge
              :value="unreadCount.value"
              :hidden="unreadCount.value === 0"
              :max="99"
              class="notice-badge"
            >
              <el-button text circle class="tb-icon-btn" title="通知中心" aria-label="通知中心">
                <Bell :size="17" />
              </el-button>
            </el-badge>
          </template>
          <div class="notice-panel">
            <div class="notice-head">
              <span class="notice-title">通知</span>
              <el-button v-if="notices.length" link type="primary" size="small" @click="clearNotices">
                清空
              </el-button>
            </div>
            <el-scrollbar max-height="340px">
              <div v-if="notices.length === 0" class="notice-empty">暂无通知</div>
              <div v-for="n in notices" :key="n.id" class="notice-item" :class="n.kind">
                <component :is="noticeIcon(n.kind)" :size="15" class="notice-icon" />
                <div class="notice-main">
                  <div class="notice-msg">{{ n.message }}</div>
                  <div class="notice-time">{{ formatNoticeTime(n.time) }}</div>
                </div>
              </div>
            </el-scrollbar>
          </div>
        </el-popover>
        <el-tooltip content="设置" placement="bottom" :show-after="250">
          <el-button
            text
            circle
            class="tb-icon-btn"
            aria-label="设置"
            @click="emit('open-settings')"
          >
            <Settings :size="17" />
          </el-button>
        </el-tooltip>
        <el-tooltip :content="themeToggleTitle" placement="bottom" :show-after="250">
          <el-button
            text
            circle
            class="tb-icon-btn"
            :aria-label="themeToggleTitle"
            @click="toggleTheme"
          >
            <component :is="themeIcon" :size="17" />
          </el-button>
        </el-tooltip>
      </div>
    </div>
  </header>
</template>
