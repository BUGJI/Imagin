<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, useId, watch, type Component } from 'vue'
import { Search, Settings as SettingsIcon } from 'lucide-vue-next'

import type { RootInfo } from '../api/types'
import { t, tp } from '../i18n'
import type { SettingsSection } from '../types/settings'
import AboutPage from './settings/AboutPage.vue'
import CachePage from './settings/CachePage.vue'
import {
  searchSettings,
  type SettingSearchResult,
  type SettingsSearchEntry,
} from './settings/catalog'
import CardPage from './settings/CardPage.vue'
import DevOptionsPage from './settings/DevOptionsPage.vue'
import EmbeddingPage from './settings/EmbeddingPage.vue'
import FavoritesPage from './settings/FavoritesPage.vue'
import FoldersPage from './settings/FoldersPage.vue'
import GridPage from './settings/GridPage.vue'
import InterfacePage from './settings/InterfacePage.vue'
import LightboxPage from './settings/LightboxPage.vue'
import OcrPage from './settings/OcrPage.vue'
import SettingsNav from './settings/SettingsNav.vue'
import ShortcutsPage from './settings/ShortcutsPage.vue'
import TagsPage from './settings/TagsPage.vue'
import ThemePage from './settings/ThemePage.vue'

const props = withDefaults(defineProps<{ section?: SettingsSection }>(), {
  section: 'theme',
})
const emit = defineEmits<{
  (e: 'close'): void
  (e: 'rebuild', root: RootInfo): void
}>()

const active = ref<SettingsSection>(props.section)
watch(
  () => props.section,
  (value) => {
    active.value = value
  },
)

const pageMap: Record<SettingsSection, Component> = {
  theme: ThemePage,
  interface: InterfacePage,
  folders: FoldersPage,
  grid: GridPage,
  card: CardPage,
  lightbox: LightboxPage,
  shortcuts: ShortcutsPage,
  cache: CachePage,
  ocr: OcrPage,
  embedding: EmbeddingPage,
  favorites: FavoritesPage,
  tags: TagsPage,
  'dev-options': DevOptionsPage,
  about: AboutPage,
}

const currentPage = computed(() => pageMap[active.value] ?? ThemePage)

const contentRef = ref<HTMLElement | null>(null)
watch(active, () => {
  clearHighlight()
  void nextTick(() => {
    if (contentRef.value) contentRef.value.scrollTop = 0
  })
})

// ---------- 设置搜索与跳转定位 ----------

const searchQuery = ref('')
const searching = computed(() => searchQuery.value.trim().length > 0)
const searchResults = computed(() => searchSettings(searchQuery.value))
const listId = useId()
const selected = ref(0)
const resultsRef = ref<HTMLElement | null>(null)

watch(searchResults, () => {
  selected.value = 0
  if (searching.value) clearHighlight()
  if (resultsRef.value) resultsRef.value.scrollTop = 0
})

/** 正在等待页面切换完成后需要定位的设置项（含快捷键速查条目） */
const pendingKey = ref<SettingsSearchEntry['key'] | null>(null)
let highlightedRow: HTMLElement | null = null
let highlightTimer = 0

function clearHighlight(): void {
  window.clearTimeout(highlightTimer)
  highlightTimer = 0
  highlightedRow?.classList.remove('setting-row-highlight')
  highlightedRow = null
}

/** 滚动到待定位的设置行并短暂高亮 */
function revealPendingSetting(): void {
  const key = pendingKey.value
  if (!key) return
  pendingKey.value = null
  const container = contentRef.value
  const marker = container?.querySelector<HTMLElement>(`[data-setting-key="${key}"]`)
  if (!container || !marker) return
  const row = marker.closest<HTMLElement>('.settings-row') ?? marker
  clearHighlight()
  const containerRect = container.getBoundingClientRect()
  const rowRect = row.getBoundingClientRect()
  const top =
    container.scrollTop +
    (rowRect.top - containerRect.top) -
    (container.clientHeight - rowRect.height) / 2
  container.scrollTo({ top: Math.max(0, top), behavior: 'smooth' })
  row.classList.add('setting-row-highlight')
  highlightedRow = row
  highlightTimer = window.setTimeout(clearHighlight, 2400)
}

function onPageAfterEnter(): void {
  revealPendingSetting()
}

function onSelectResult(result: SettingSearchResult): void {
  const { entry } = result
  searchQuery.value = ''
  pendingKey.value = entry.key
  if (active.value === entry.section) {
    void nextTick(revealPendingSetting)
    return
  }
  active.value = entry.section
}

function isImeEvent(event: Event | KeyboardEvent): boolean {
  return event instanceof KeyboardEvent && (event.isComposing || event.keyCode === 229)
}

function moveSelection(event: Event | KeyboardEvent, step: number): void {
  const count = searchResults.value.length
  if (!count || isImeEvent(event)) return
  event.preventDefault()
  selected.value = (selected.value + step + count) % count
  void nextTick(() => {
    resultsRef.value?.children[selected.value]?.scrollIntoView({ block: 'nearest' })
  })
}

function onSearchEnter(event: Event | KeyboardEvent): void {
  if (isImeEvent(event)) return
  event.preventDefault()
  const result = searchResults.value[selected.value]
  if (result) onSelectResult(result)
}

function onSearchEsc(event: Event | KeyboardEvent): void {
  if (isImeEvent(event)) return
  if (!searchQuery.value) return
  // 有搜索词时先清空搜索，避免 Esc 直接关闭整个设置弹窗
  event.stopPropagation()
  searchQuery.value = ''
}

function onVisible(visible: boolean): void {
  if (!visible) emit('close')
}

function onPageRebuild(root: RootInfo): void {
  emit('rebuild', root)
}

onBeforeUnmount(clearHighlight)
</script>

<template>
  <el-dialog
    :model-value="true"
    width="min(1160px, calc(100vw - 48px))"
    top="24px"
    append-to-body
    class="settings-dialog"
    modal-class="settings-overlay"
    @update:model-value="onVisible"
  >
    <template #header>
      <div class="settings-header">
        <SettingsIcon :size="20" />
        <span>{{ t('settings.title') }}</span>
      </div>
    </template>

    <div class="settings-layout">
      <aside class="settings-side">
        <div class="settings-search">
          <el-input
            v-model="searchQuery"
            :placeholder="t('settings.searchPlaceholder')"
            :aria-label="t('settings.searchPlaceholder')"
            container-role="combobox"
            aria-autocomplete="list"
            :aria-expanded="searching"
            :aria-controls="searching ? listId : undefined"
            :aria-activedescendant="searchResults.length ? `${listId}-${selected}` : undefined"
            clearable
            @keydown.up="moveSelection($event, -1)"
            @keydown.down="moveSelection($event, 1)"
            @keydown.enter="onSearchEnter"
            @keydown.esc="onSearchEsc"
          >
            <template #prefix>
              <el-icon><Search :size="14" /></el-icon>
            </template>
          </el-input>
        </div>

        <SettingsNav v-if="!searching" v-model="active" />
        <div
          v-else
          :id="listId"
          ref="resultsRef"
          class="settings-search-results"
          role="listbox"
          :aria-label="t('settings.searchResultsAria')"
        >
          <button
            v-for="(result, index) in searchResults"
            :id="`${listId}-${index}`"
            :key="result.entry.key"
            type="button"
            role="option"
            :aria-selected="index === selected"
            tabindex="-1"
            class="settings-search-item"
            @click="onSelectResult(result)"
          >
            <span class="settings-search-item-head">
              <span class="settings-search-label">{{ result.entry.label }}</span>
              <span class="settings-search-path">
                {{ result.groupLabel ? `${result.groupLabel} · ` : '' }}{{ result.pageLabel }}
              </span>
            </span>
            <span v-if="result.entry.desc" class="settings-search-desc">
              {{ result.entry.desc }}
            </span>
          </button>
        </div>
        <p v-if="searching" class="settings-search-hint" role="status">
          {{ searchResults.length ? tp('settings.searchHint', searchResults.length) : t('settings.searchEmpty') }}
        </p>
      </aside>

      <div ref="contentRef" class="settings-content">
        <Transition name="fade" mode="out-in" @after-enter="onPageAfterEnter">
          <component
            :is="currentPage"
            :key="active"
            @rebuild="onPageRebuild"
            @close="emit('close')"
          />
        </Transition>
      </div>
    </div>
  </el-dialog>
</template>
