<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import {
  ChevronLeft,
  ChevronRight,
  ImageOff,
  Info,
  RotateCcw,
  ZoomIn,
  ZoomOut,
} from 'lucide-vue-next'

import type { ImageItem } from '../api/types'
import { t } from '../i18n'
import { useLightboxPreload } from '../composables/useLightboxPreload'
import { useLightboxTags } from '../composables/useLightboxTags'
import { useLightboxTransform } from '../composables/useLightboxTransform'
import { toggleFavoriteAndSync } from '../stores/coordinator'
import { isFavorite } from '../stores/favorites'
import {
  copyImageContent,
  copyImageFile,
  copyImagePath,
  revealImage,
} from '../stores/imageActions'
import {
  favoritesEnabled,
  lightboxCopyAction,
  lightboxZoomMax,
  lightboxDeferPreload,
  lightboxPreloadRadius,
  lightboxZoomMin,
  lightboxZoomStep,
  tagsEnabled,
  wheelAction,
} from '../stores/preferences'
import { imageKey, origImageVersion } from '../utils/imageKey'
import { imageUrl } from '../utils/url'
import { createWheelNavigator } from '../utils/wheelNav'
import LightboxInfoPanel from './lightbox/LightboxInfoPanel.vue'
import LightboxToolbar from './lightbox/LightboxToolbar.vue'

const props = defineProps<{ items: ImageItem[]; rootId: number; index: number }>()
const emit = defineEmits<{
  (e: 'update:index', value: number): void
  (e: 'close'): void
}>()

const LOADING_INDICATOR_DELAY_MS = 180
const FOCUSABLE_SELECTOR =
  'a[href], button:not([disabled]), textarea:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])'

const rootRef = ref<HTMLDivElement | null>(null)
const stageRef = ref<HTMLDivElement | null>(null)
const imgRef = ref<HTMLImageElement | null>(null)
const infoOpen = ref(false)
const loading = ref(true)
const showLoading = ref(false)
const failed = ref(false)
const useThumbFallback = ref(false)
const naturalW = ref(0)
const naturalH = ref(0)
const copied = ref<'' | 'file' | 'content' | 'path'>('')
/** 复制原文件 / 图片内容进行中：避免连按 Ctrl+C 并发解码大图 */
const copying = ref(false)
const tagPickerOpen = ref(false)

let previouslyFocused: HTMLElement | null = null
let copiedTimer = 0
let loadingDelayTimer = 0

// 灯箱缩放上下限与步长由「设置 - 开发者选项」控制（修改后立即生效）
const zoomMin = computed(() => Math.max(0.05, lightboxZoomMin.value))
const zoomMaxLimit = computed(() => Math.max(zoomMin.value, lightboxZoomMax.value))
const zoomStep = computed(() => Math.max(1.01, lightboxZoomStep.value))

const current = computed<ImageItem | null>(() => props.items[props.index] ?? null)
/** 当前图片所属根目录（跨根目录搜索结果可能来自其他根） */
const itemRootId = computed(() => current.value?.rootId ?? props.rootId)

const {
  scale,
  tx,
  ty,
  dragging,
  clampPan,
  resetTransform,
  setBaseSize,
  zoomBy,
  onPointerDown,
  onPointerMove,
  onPointerUp,
} = useLightboxTransform({ imgRef, stageRef, zoomMin, zoomMax: zoomMaxLimit })

const { isFailed, markFailed, preloadNeighbors, cancelPreload } = useLightboxPreload(
  () => props.items,
  () => props.index,
  () => props.rootId,
  () => ({ radius: lightboxPreloadRadius.value, defer: lightboxDeferPreload.value }),
)

const { tagNames, tagReadState, tagSaving, tagOptions, refreshCurrentMeta, onTagNamesChange } =
  useLightboxTags(
    () => current.value,
    () => props.rootId,
  )

const fav = computed(() =>
  current.value ? isFavorite(itemRootId.value, current.value.rel) : false,
)

const origSrc = computed(() =>
  current.value
    ? imageUrl(itemRootId.value, current.value.rel, 'orig', origImageVersion(current.value))
    : '',
)
const thumbSrc = computed(() =>
  current.value
    ? imageUrl(itemRootId.value, current.value.rel, 'thumb', current.value.thumbVersion)
    : '',
)
const src = computed(() => (useThumbFallback.value ? thumbSrc.value : origSrc.value))

/** Ctrl+C 的行为由「设置 → 快捷键」决定：复制原文件或复制图片内容 */
const copyModeLabel = computed(() =>
  lightboxCopyAction.value === 'content' ? t('common.copyContent') : t('common.copyFile'),
)
const copyTooltip = computed(() => {
  if (copying.value) return t('lightbox.copying')
  if (copied.value === 'file') return t('lightbox.copiedFile')
  if (copied.value === 'content') return t('lightbox.copiedContent')
  return `${copyModeLabel.value} (Ctrl+C)`
})

const dimsText = computed(() => {
  const item = current.value
  if (!item) return '-'
  const w = item.width ?? naturalW.value
  const h = item.height ?? naturalH.value
  return w && h ? `${w} × ${h}` : '-'
})

const thumbStateText = computed(() => {
  const item = current.value
  if (!item) return '-'
  if (useThumbFallback.value) return t('lightbox.cache.thumbFallback')
  return item.hasThumb ? t('lightbox.cache.cached') : t('lightbox.cache.uncached')
})

async function toggleFav(): Promise<void> {
  const item = current.value
  if (!item || !favoritesEnabled.value) return
  const rid = item.rootId ?? props.rootId
  await toggleFavoriteAndSync(rid, item.rel)
}

function resetView(): void {
  resetTransform()
  setBaseSize(0, 0)
  loading.value = true
  failed.value = false
  useThumbFallback.value = false
  naturalW.value = 0
  naturalH.value = 0
}

// 旧节点移除后仍可能收到事件。即便翻回同一 URL，也只处理当前节点。
function onImgLoad(event: Event): void {
  const img = imgRef.value
  if (!img || event.target !== img) return
  naturalW.value = img.naturalWidth
  naturalH.value = img.naturalHeight
  setBaseSize(img.clientWidth, img.clientHeight)
  loading.value = false
  failed.value = false
  clampPan()
}

function onImgError(event: Event): void {
  const item = current.value
  if (!item || !imgRef.value || event.target !== imgRef.value) return
  if (!useThumbFallback.value && item.hasThumb) {
    // 浏览器/WebView 无法直接解码原图（如 TIFF/TGA 等）：尝试降级到缓存缩略图
    useThumbFallback.value = true
    loading.value = true
    return
  }
  markFailed(item)
  loading.value = false
  failed.value = true
}

/** 切换图片：到首尾即停（不循环回绕），自动跳过本次会话中无法解码的图片 */
function go(delta: number): boolean {
  const count = props.items.length
  if (count <= 1) return false
  let candidate = props.index + delta
  while (candidate >= 0 && candidate < count) {
    const item = props.items[candidate]
    if (item && !isFailed(item)) {
      if (candidate !== props.index) emit('update:index', candidate)
      return true
    }
    candidate += delta
  }
  return false
}

const wheelNav = createWheelNavigator({
  navigate: (direction) => go(direction),
})

function onWheel(event: WheelEvent): void {
  if (wheelAction.value !== 'navigate') {
    if (event.deltaY === 0) return
    zoomBy(event.deltaY > 0 ? 1 / zoomStep.value : zoomStep.value)
    return
  }
  wheelNav.handleWheel(event.deltaY, event.deltaMode)
}

function onBackdropClick(): void {
  emit('close')
}

function currentItemKey(): string | null {
  const item = current.value
  return item ? imageKey(item, props.rootId) : null
}

function flashCopied(kind: 'file' | 'content' | 'path', key: string): void {
  // 解码 / 复制期间可能已切到其他图片：不要把“已复制”标记打到新图上
  if (currentItemKey() !== key) return
  copied.value = kind
  window.clearTimeout(copiedTimer)
  copiedTimer = window.setTimeout(() => {
    copied.value = ''
  }, 1600)
}

async function copyFile(): Promise<void> {
  const item = current.value
  if (!item) return
  if (await copyImageFile(itemRootId.value, item.rel)) {
    flashCopied('file', imageKey(item, props.rootId))
  }
}

async function copyContent(): Promise<void> {
  const item = current.value
  if (!item) return
  if (await copyImageContent(itemRootId.value, item.rel)) {
    flashCopied('content', imageKey(item, props.rootId))
  }
}

async function copyPath(): Promise<void> {
  const item = current.value
  if (!item) return
  if (await copyImagePath(itemRootId.value, item.rel)) {
    flashCopied('path', imageKey(item, props.rootId))
  }
}

/** 复制按钮 / Ctrl+C：按设置复制原文件或图片内容；同一时间只允许一个复制任务 */
async function copyCurrent(): Promise<void> {
  if (copying.value) return
  copying.value = true
  try {
    if (lightboxCopyAction.value === 'content') await copyContent()
    else await copyFile()
  } finally {
    copying.value = false
  }
}

async function reveal(): Promise<void> {
  const item = current.value
  if (!item) return
  await revealImage(itemRootId.value, item.rel)
}

function isEditableTarget(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null
  if (!el || !el.tagName) return false
  return (
    el.tagName === 'INPUT' ||
    el.tagName === 'TEXTAREA' ||
    el.tagName === 'SELECT' ||
    el.isContentEditable === true
  )
}

function trapTab(event: KeyboardEvent): void {
  const root = rootRef.value
  if (!root) return
  const list = Array.from(root.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter(
    (el) => el.getClientRects().length > 0,
  )
  if (list.length === 0) {
    event.preventDefault()
    return
  }
  const first = list[0]!
  const last = list[list.length - 1]!
  const active = document.activeElement as HTMLElement | null
  const inside = !!active && root.contains(active)
  if (!inside) {
    event.preventDefault()
    first.focus()
    return
  }
  if (event.shiftKey && (active === first || active === root)) {
    event.preventDefault()
    last.focus()
  } else if (!event.shiftKey && active === last) {
    event.preventDefault()
    first.focus()
  }
}

function onKeyDown(event: KeyboardEvent): void {
  if (event.key === 'Tab') {
    trapTab(event)
    return
  }
  if (isEditableTarget(event.target)) return
  if (event.ctrlKey || event.metaKey) {
    if (event.altKey) return
    const key = event.key.toLowerCase()
    if (key === 'c') {
      event.preventDefault()
      if (event.shiftKey) void copyPath()
      else void copyCurrent()
    }
    return
  }
  if (event.altKey) return
  switch (event.key) {
    case 'Escape':
      event.preventDefault()
      emit('close')
      break
    case 'ArrowLeft':
      event.preventDefault()
      go(-1)
      break
    case 'ArrowRight':
      event.preventDefault()
      go(1)
      break
    case '0':
      resetTransform()
      break
    case '+':
    case '=':
      zoomBy(zoomStep.value)
      break
    case '-':
      zoomBy(1 / zoomStep.value)
      break
    case 'i':
    case 'I':
      infoOpen.value = !infoOpen.value
      break
    case 's':
    case 'S':
      void toggleFav()
      break
    default:
      break
  }
}

// 加载提示延迟出现，快速切换命中缓存时不闪烁；仅在长时间加载时显示在角落
watch(loading, (isLoading) => {
  window.clearTimeout(loadingDelayTimer)
  if (!isLoading) {
    showLoading.value = false
    return
  }
  showLoading.value = false
  loadingDelayTimer = window.setTimeout(() => {
    loadingDelayTimer = 0
    if (loading.value) showLoading.value = true
  }, LOADING_INDICATOR_DELAY_MS)
}, { immediate: true })

// 刷新标签视图会替换整个列表。同一原图 URL 不会再次触发 load，不能重置加载或缩放。
watch(origSrc, () => {
  copied.value = ''
  window.clearTimeout(copiedTimer)
  resetView()
  const item = current.value
  if (item && isFailed(item)) {
    loading.value = false
    failed.value = true
  }
  void refreshCurrentMeta()
})

watch(
  [() => props.items, () => props.index, lightboxPreloadRadius, lightboxDeferPreload],
  preloadNeighbors,
)

// 信息面板展开 / 收起会改变舞台宽度，重新校正放大后的平移边界
watch(infoOpen, () => {
  void nextTick(clampPan)
})

function onWindowResize(): void {
  clampPan()
}

onMounted(() => {
  previouslyFocused = document.activeElement instanceof HTMLElement ? document.activeElement : null
  document.body.classList.add('lightbox-open')
  window.addEventListener('keydown', onKeyDown)
  window.addEventListener('resize', onWindowResize)
  preloadNeighbors()
  void refreshCurrentMeta()
  void nextTick(() => {
    rootRef.value?.focus()
  })
})

onBeforeUnmount(() => {
  document.body.classList.remove('lightbox-open')
  window.removeEventListener('keydown', onKeyDown)
  window.removeEventListener('resize', onWindowResize)
  window.clearTimeout(copiedTimer)
  window.clearTimeout(loadingDelayTimer)
  wheelNav.dispose()
  cancelPreload()
  // preventScroll：关闭灯箱时网格已主动滚动到当前图片，避免焦点归还又把网格滚回原卡片
  previouslyFocused?.focus?.({ preventScroll: true })
})
</script>

<template>
  <Teleport to="body">
    <div
      ref="rootRef"
      class="lb-root"
      role="dialog"
      aria-modal="true"
      :aria-label="t('lightbox.previewAria')"
      tabindex="-1"
    >
      <header class="lb-top">
        <div class="lb-title">
          <span class="lb-name" :title="current?.rel">{{ current?.name }}</span>
          <span class="lb-count">{{ index + 1 }} / {{ items.length }}</span>
        </div>
        <LightboxToolbar
          v-model:tagNames="tagNames"
          v-model:tagPickerOpen="tagPickerOpen"
          v-model:infoOpen="infoOpen"
          :favorite="fav"
          :favorites-enabled="favoritesEnabled"
          :tags-enabled="tagsEnabled"
          :tag-options="tagOptions"
          :tag-read-state="tagReadState"
          :tag-saving="tagSaving"
          :copied="copied"
          :copy-mode="lightboxCopyAction"
          :copy-mode-label="copyModeLabel"
          :copy-tooltip="copyTooltip"
          :copying="copying"
          @toggle-favorite="toggleFav"
          @save-tags="onTagNamesChange"
          @retry-tags="refreshCurrentMeta"
          @copy-current="copyCurrent"
          @copy-path="copyPath"
          @reveal="reveal"
          @close="emit('close')"
        />
      </header>

      <div class="lb-body">
        <div
          ref="stageRef"
          class="lb-stage"
          @click.self="onBackdropClick"
          @wheel.prevent="onWheel"
        >
        <button
          v-if="index > 0"
          class="lb-nav lb-prev"
          :title="t('lightbox.previous')"
          :aria-label="t('lightbox.previousAria')"
          @click="go(-1)"
        >
          <ChevronLeft :size="28" />
        </button>

        <div
          v-if="current && !failed"
          class="lb-figure"
          :class="{ zoomed: scale > 1.001, dragging }"
          @dblclick="resetTransform"
          @pointerdown="onPointerDown"
          @pointermove="onPointerMove"
          @pointerup="onPointerUp"
          @pointercancel="onPointerUp"
          @dragstart.prevent
        >
          <!-- 原图加载期间先用模糊的缓存缩略图占位，减少空白等待感 -->
          <img
            v-if="loading && current.hasThumb"
            class="lb-placeholder"
            :src="thumbSrc"
            alt=""
            aria-hidden="true"
            decoding="async"
            draggable="false"
          />
          <img
            ref="imgRef"
            :key="src"
            class="lb-img"
            :class="{ 'is-loading': loading }"
            :src="src"
            :alt="current.name"
            decoding="async"
            fetchpriority="high"
            draggable="false"
            :style="{ transform: `translate(${tx}px, ${ty}px) scale(${scale})` }"
            @load="onImgLoad"
            @error="onImgError"
          />
        </div>

        <Transition name="lb-fade">
          <div v-if="showLoading && !failed" class="lb-loading" role="status" aria-live="polite">
            <span class="spinner small"></span>
            <span>{{ useThumbFallback ? t('lightbox.loadingThumb') : t('lightbox.loadingOriginal') }}</span>
          </div>
        </Transition>

        <div v-if="failed" class="lb-failed">
          <ImageOff :size="40" />
          <p>{{ t('lightbox.failedTitle') }}</p>
          <span>{{ t('lightbox.failedDesc') }}</span>
        </div>

        <button
          v-if="index < items.length - 1"
          class="lb-nav lb-next"
          :title="t('lightbox.next')"
          :aria-label="t('lightbox.nextAria')"
          @click="go(1)"
        >
          <ChevronRight :size="28" />
        </button>

        <div v-if="useThumbFallback && !failed && !loading" class="lb-notice">
          <Info :size="14" />
          <span>{{ t('lightbox.showingThumb') }}</span>
        </div>

        <div class="lb-controls">
          <el-tooltip :content="t('lightbox.zoomOut')" placement="top" :show-after="300">
            <button class="lb-icon-btn" :aria-label="t('lightbox.zoomOutAria')" @click="zoomBy(1 / zoomStep)">
              <ZoomOut :size="18" />
            </button>
          </el-tooltip>
          <el-tooltip :content="t('lightbox.resetZoom')" placement="top" :show-after="300">
            <button class="lb-zoom" @click="resetTransform">{{ Math.round(scale * 100) }}%</button>
          </el-tooltip>
          <el-tooltip :content="t('lightbox.zoomIn')" placement="top" :show-after="300">
            <button class="lb-icon-btn" :aria-label="t('lightbox.zoomInAria')" @click="zoomBy(zoomStep)">
              <ZoomIn :size="18" />
            </button>
          </el-tooltip>
          <span class="lb-sep"></span>
          <el-tooltip :content="t('lightbox.fitWindow')" placement="top" :show-after="300">
            <button class="lb-icon-btn" :aria-label="t('lightbox.fitWindow')" @click="resetTransform">
              <RotateCcw :size="17" />
            </button>
          </el-tooltip>
        </div>

        <div class="lb-hint">
          <kbd>←</kbd><kbd>→</kbd> {{ t('lightbox.hints.switch') }} · <kbd>Esc</kbd> {{ t('lightbox.hints.close') }} ·
          {{ t('lightbox.hints.wheel') }}{{ wheelAction === 'navigate' ? t('lightbox.hints.wheelNavigate') : t('lightbox.hints.wheelZoom') }} ·
          {{ t('lightbox.hints.reset') }} · <kbd>I</kbd> {{ t('lightbox.hints.info') }} · <kbd>Ctrl+C</kbd>
          {{ lightboxCopyAction === 'content' ? t('common.copyContent') : t('common.copyFile') }}
        </div>

        </div>

        <LightboxInfoPanel
          v-if="infoOpen && current"
          :item="current"
          :dims-text="dimsText"
          :thumb-state-text="thumbStateText"
          :favorite="fav"
          :favorites-enabled="favoritesEnabled"
          :tags-enabled="tagsEnabled"
          :tag-read-state="tagReadState"
          :tag-names="tagNames"
        />
      </div>
    </div>
  </Teleport>
</template>
