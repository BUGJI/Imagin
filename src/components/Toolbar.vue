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
  Sparkles,
  Sun,
} from 'lucide-vue-next'

import type { RootInfo } from '../api/types'
import type { SettingsSection } from '../types/settings'
import { t, tp } from '../i18n'
import JobStatusCard from './JobStatusCard.vue'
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
  reloadCurrentView,
  rerankCurrent,
  searchText,
  selectRoot,
  setSearchMode,
} from '../stores/library'
import {
  embeddingEnabled,
  embeddingReady,
  rerankEnabled,
  rerankMode,
  rerankReady,
} from '../stores/embedding'
import { job } from '../stores/job'
import { model as ocrModel, ocrEnabled, downloadPercent } from '../stores/ocr'
import { ZOOM_MIN, itemZoom, viewMode, zoomMax } from '../stores/preferences'
import { rootManagerOpen } from '../stores/rootManager'
import { rootDisplayName } from '../stores/rootPrefs'
import { darkDefaultBlack, theme, toggleTheme } from '../stores/theme'
import { errorText } from '../stores/toast'
import { formatCount } from '../utils/format'

defineProps<{ sidebarCollapsed: boolean }>()
const emit = defineEmits<{
  (e: 'toggle-sidebar'): void
  (e: 'open-settings', section?: SettingsSection): void
}>()

const searchRef = ref<InputInstance | null>(null)
const rootSwitcherOpen = ref(false)
const semanticStatusOpen = ref(false)

const heading = computed(() => {
  if (library.view === 'favorites') return t('toolbar.favoritesHeading')
  if (library.view === 'tag') return t('toolbar.tagHeading', { tag: library.activeTagName })
  if (library.query) {
    return library.searchMode === 'semantic'
      ? t('toolbar.semanticResults')
      : t('toolbar.searchResults')
  }
  return activeRoot.value ? rootDisplayName(activeRoot.value) : 'Imagin'
})

const searchPlaceholder = computed(() => {
  if (library.searchMode === 'semantic') return t('embedding.searchPlaceholder')
  return t(ocrEnabled.value ? 'ocr.search' : 'toolbar.searchPlaceholder')
})

const searchTitle = computed(() => {
  if (library.searchMode === 'semantic') return t('embedding.searchHint')
  return t(ocrEnabled.value ? 'ocr.searchHint' : 'toolbar.searchTitle')
})

const searchModeSwitchTitle = computed(() => {
  if (!embeddingReady.value) return t('embedding.notConfigured')
  return t('embedding.modeSwitchHint')
})

const semanticCoverage = computed(() =>
  library.searchMode === 'semantic' &&
  library.query !== '' &&
  library.semanticQueried &&
  !library.semanticError
    ? library.semanticCoverage
    : null,
)

const semanticActiveWithResults = computed(
  () => semanticCoverage.value !== null && library.total > 0,
)

const semanticHasWarning = computed(
  () =>
    library.semanticSkippedRoots.length > 0 ||
    library.semanticStale ||
    (rerankEnabled.value && library.semanticRerankError !== null) ||
    (semanticCoverage.value?.failed ?? 0) > 0,
)

const semanticAttentionCount = computed(() => {
  const coverage = semanticCoverage.value
  let count = 0
  if (library.semanticSkippedRoots.length > 0) count++
  if (library.semanticStale) count++
  if (rerankEnabled.value && library.semanticRerankError) count++
  if (coverage && coverage.failed > 0) count++
  if (coverage && coverage.pending > 0) count++
  return count
})

const showSemanticStatus = computed(
  () => semanticActiveWithResults.value && semanticAttentionCount.value > 0,
)

const showManualRerank = computed(
  () =>
    semanticActiveWithResults.value &&
    rerankEnabled.value &&
    rerankMode.value === 'manual' &&
    library.semanticSearchId !== null,
)

function closeSemanticStatus(): void {
  semanticStatusOpen.value = false
}

function onSemanticRerank(): void {
  closeSemanticStatus()
  void rerankCurrent()
}

function onSemanticReload(): void {
  closeSemanticStatus()
  void reloadCurrentView()
}

function openEmbeddingSettings(): void {
  closeSemanticStatus()
  emit('open-settings', 'embedding')
}

const totalText = computed(() => {
  const root = activeRoot.value
  if (!root) return ''
  const name = rootDisplayName(root)
  if (library.view === 'favorites') {
    return tp('toolbar.favoritesSummary', library.total, { name })
  }
  if (library.view === 'tag') {
    return tp('toolbar.tagSummary', library.total, { name })
  }
  if (library.query) {
    const count = tp('toolbar.searchCount', library.total)
    const coverage = semanticCoverage.value
    if (!coverage) return count
    return `${count} · ${t('embedding.coverageShort', {
      usable: coverage.usable,
      total: coverage.total,
    })}`
  }
  const folderText = library.folder ? ` · ${library.folder}` : ''
  return `${tp('common.imageCount', library.total)}${folderText}`
})

const totalTitle = computed(() => {
  const coverage = semanticCoverage.value
  if (!coverage) return totalText.value
  return t('embedding.coverageBanner', {
    profile: library.semanticProfileName,
    usable: coverage.usable,
    total: coverage.total,
  })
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

function onSearchModeChange(value: boolean | string | number): void {
  if (typeof value !== 'boolean') return
  setSearchMode(value ? 'semantic' : 'keyword')
}

function toggleSearchMode(): void {
  if (!embeddingReady.value) return
  setSearchMode(library.searchMode === 'semantic' ? 'keyword' : 'semantic')
}

const themeToggleTitle = computed(() => {
  if (theme.value !== 'light') return t('toolbar.themeToLight')
  return darkDefaultBlack.value ? t('toolbar.themeToBlack') : t('toolbar.themeToDark')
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

function onJobOpenSettings(section: SettingsSection): void {
  emit('open-settings', section)
}

defineExpose({ focusSearch })
</script>

<template>
  <header class="toolbar">
    <div class="tb-row">
      <div class="tb-left">
        <el-tooltip
          :content="sidebarCollapsed ? t('toolbar.expandSidebar') : t('toolbar.collapseSidebar')"
          placement="bottom"
          :show-after="250"
        >
          <el-button
            text
            circle
            class="tb-icon-btn"
            :aria-label="sidebarCollapsed ? t('toolbar.expandSidebar') : t('toolbar.collapseSidebar')"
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
          <span>{{ t('toolbar.backToFolder') }}</span>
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
                :title="t('toolbar.switchFolderTitle', { path: activeRoot.path })"
                :aria-expanded="rootSwitcherOpen"
                aria-haspopup="listbox"
                :aria-label="t('toolbar.switchFolderAria')"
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
          <span v-if="activeRoot" class="tb-meta" :title="totalTitle">{{ totalText }}</span>
          <el-popover
            v-if="showSemanticStatus"
            v-model:visible="semanticStatusOpen"
            placement="bottom-start"
            :width="320"
            trigger="click"
          >
            <template #reference>
              <button
                type="button"
                class="semantic-status-chip"
                :class="{ warn: semanticHasWarning }"
                :title="t('embedding.semanticStatusDetails')"
                :aria-label="t('embedding.semanticStatusDetails')"
              >
                <component :is="semanticHasWarning ? CircleAlert : Info" :size="13" />
                <span>{{ t('embedding.statusAttention', { count: semanticAttentionCount }) }}</span>
              </button>
            </template>
            <div class="semantic-status-panel">
              <div class="semantic-status-head">
                {{
                  t('embedding.coverageBanner', {
                    profile: library.semanticProfileName,
                    usable: library.semanticCoverage?.usable ?? 0,
                    total: library.semanticCoverage?.total ?? 0,
                  })
                }}
              </div>
              <ul class="semantic-status-list">
                <li v-if="library.semanticSkippedRoots.length" class="warn">
                  {{ t('embedding.skippedRoots', { count: library.semanticSkippedRoots.length }) }}
                </li>
                <li v-if="library.semanticStale" class="warn">
                  {{ t('embedding.staleHint') }}
                </li>
                <li v-if="rerankEnabled && library.semanticRerankLoading">
                  {{ t('embedding.reranking') }}
                </li>
                <li v-else-if="rerankEnabled && library.semanticReranked && !library.semanticRerankError">
                  {{
                    t('embedding.rerankedWith', {
                      profile: library.semanticRerankProfileName,
                      count: library.semanticRerankedCount,
                    })
                  }}
                </li>
                <li v-if="rerankEnabled && library.semanticRerankError" class="warn">
                  {{
                    t('embedding.rerankFailedHint', {
                      reason: errorText(library.semanticRerankError),
                    })
                  }}
                </li>
                <li v-if="(library.semanticCoverage?.failed ?? 0) > 0" class="warn">
                  {{
                    t('embedding.failedCount', {
                      count: formatCount(library.semanticCoverage?.failed ?? 0),
                    })
                  }}
                </li>
                <li v-if="(library.semanticCoverage?.pending ?? 0) > 0">
                  {{
                    t('embedding.pendingCount', {
                      count: formatCount(library.semanticCoverage?.pending ?? 0),
                    })
                  }}
                </li>
              </ul>
              <div class="semantic-status-actions">
                <el-button
                  v-if="rerankEnabled && rerankMode === 'manual' && library.semanticSearchId"
                  size="small"
                  :loading="library.semanticRerankLoading"
                  :disabled="!rerankReady || library.semanticRerankLoading || library.semanticStale"
                  :title="
                    rerankReady
                      ? t('embedding.rerankCurrentHint')
                      : t('embedding.rerankNotConfiguredHint')
                  "
                  @click="onSemanticRerank"
                >
                  {{
                    library.semanticReranked
                      ? t('embedding.rerankAgain')
                      : t('embedding.rerankCurrent')
                  }}
                </el-button>
                <el-button
                  v-if="library.semanticStale"
                  size="small"
                  type="primary"
                  @click="onSemanticReload"
                >
                  {{ t('embedding.searchAgain') }}
                </el-button>
                <el-button
                  v-if="(library.semanticCoverage?.pending ?? 0) > 0"
                  size="small"
                  @click="openEmbeddingSettings"
                >
                  {{
                    t('embedding.continueBuildCount', {
                      count: library.semanticCoverage?.pending ?? 0,
                    })
                  }}
                </el-button>
                <el-button
                  v-if="(library.semanticCoverage?.failed ?? 0) > 0"
                  size="small"
                  @click="openEmbeddingSettings"
                >
                  {{
                    t('embedding.retryFailedCount', {
                      count: library.semanticCoverage?.failed ?? 0,
                    })
                  }}
                </el-button>
                <el-button size="small" link type="primary" @click="openEmbeddingSettings">
                  {{ t('embedding.openSettings') }}
                </el-button>
              </div>
            </div>
          </el-popover>
        </div>
      </div>

      <div class="tb-actions">
        <span v-if="ocrModel?.downloading" class="tb-meta" role="status">
          {{ t('ocr.downloadProgress', { percent: downloadPercent }) }}
        </span>
        <div
          v-if="embeddingEnabled"
          class="search-mode-switch"
          :class="{ active: library.searchMode === 'semantic', disabled: !embeddingReady }"
          :title="searchModeSwitchTitle"
        >
          <span class="search-mode-label" @click="toggleSearchMode">
            {{ t('embedding.modeSwitch') }}
          </span>
          <el-switch
            class="search-mode-toggle"
            :model-value="library.searchMode === 'semantic'"
            :disabled="!embeddingReady"
            :aria-label="t('embedding.modeSwitch')"
            @change="onSearchModeChange"
          />
        </div>
        <button
          v-if="embeddingEnabled && !embeddingReady"
          type="button"
          class="search-mode-hint"
          :title="t('embedding.notConfigured')"
          @click="emit('open-settings', 'embedding')"
        >
          {{ t('embedding.configureNow') }}
        </button>
        <el-input
          ref="searchRef"
          v-model="searchText"
          class="search-box"
          :class="{ 'semantic-mode': library.searchMode === 'semantic' }"
          :disabled="!activeRoot"
          :placeholder="searchPlaceholder"
          :aria-label="searchPlaceholder"
          :title="searchTitle"
          clearable
          @input="onSearchInput"
          @clear="clearSearch"
          @keydown="onSearchKeydown"
        >
          <template #prefix>
            <el-icon>
              <component :is="library.searchMode === 'semantic' ? Sparkles : Search" :size="15" />
            </el-icon>
          </template>
        </el-input>

        <el-tooltip
          v-if="showManualRerank"
          :content="
            rerankReady ? t('embedding.rerankCurrentHint') : t('embedding.rerankNotConfiguredHint')
          "
          placement="bottom"
          :show-after="250"
        >
          <el-button
            text
            circle
            class="tb-icon-btn semantic-rerank-btn"
            :class="{ active: library.semanticReranked }"
            :loading="library.semanticRerankLoading"
            :disabled="!rerankReady || library.semanticRerankLoading || library.semanticStale"
            :aria-label="
              library.semanticReranked ? t('embedding.rerankAgain') : t('embedding.rerankCurrent')
            "
            @click="rerankCurrent()"
          >
            <Sparkles v-if="!library.semanticRerankLoading" :size="16" />
          </el-button>
        </el-tooltip>

        <div class="view-toggle" role="group" :aria-label="t('toolbar.viewModeAria')">
          <el-tooltip :content="t('toolbar.masonry')" placement="bottom" :show-after="250">
            <el-button
              circle
              class="tb-icon-btn"
              :class="{ active: viewMode === 'masonry' }"
              :aria-pressed="viewMode === 'masonry'"
              :aria-label="t('toolbar.masonry')"
              @click="viewMode = 'masonry'"
            >
              <LayoutGrid :size="16" />
            </el-button>
          </el-tooltip>
          <el-tooltip :content="t('toolbar.grid')" placement="bottom" :show-after="250">
            <el-button
              circle
              class="tb-icon-btn"
              :class="{ active: viewMode === 'grid' }"
              :aria-pressed="viewMode === 'grid'"
              :aria-label="t('toolbar.grid')"
              @click="viewMode = 'grid'"
            >
              <Grid3x3 :size="16" />
            </el-button>
          </el-tooltip>
        </div>

        <div class="size-slider" :title="t('toolbar.adjustZoomTitle')">
          <el-tooltip :content="t('toolbar.zoomHint')" placement="bottom" :show-after="200">
            <el-icon class="size-slider-icon"><ImageIcon :size="14" /></el-icon>
          </el-tooltip>
          <el-slider
            v-model="itemZoom"
            :min="ZOOM_MIN"
            :max="zoomMax"
            :step="0.1"
            :show-tooltip="false"
            size="small"
            :aria-label="t('toolbar.cardZoomAria')"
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
              <el-button
                text
                circle
                class="tb-icon-btn"
                :title="t('toolbar.noticeCenter')"
                :aria-label="t('toolbar.noticeCenter')"
              >
                <Bell :size="17" />
              </el-button>
            </el-badge>
          </template>
          <div class="notice-panel">
            <div class="notice-head">
              <span class="notice-title">{{ t('toolbar.noticesTitle') }}</span>
              <el-button v-if="notices.length" link type="primary" size="small" @click="clearNotices">
                {{ t('common.clear') }}
              </el-button>
            </div>
            <div v-if="job.running" class="notice-active">
              <div class="notice-section-title">{{ t('jobDock.inProgress') }}</div>
              <JobStatusCard embedded @open-settings="onJobOpenSettings" />
            </div>
            <el-scrollbar max-height="340px">
              <div v-if="notices.length === 0" class="notice-empty">
                {{ t('toolbar.noticeEmpty') }}
              </div>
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
        <el-tooltip :content="t('toolbar.settings')" placement="bottom" :show-after="250">
          <el-button
            text
            circle
            class="tb-icon-btn"
            :aria-label="t('toolbar.settings')"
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
