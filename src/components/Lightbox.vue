<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import {
  ChevronLeft,
  ChevronRight,
  Files,
  FolderOpen,
  ImageOff,
  Info,
  Link2,
  RotateCcw,
  Star,
  Tags,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-vue-next'

import type { ImageItem, TagInfo } from '../api/types'
import { isFavorite, toggleFavorite } from '../stores/favorites'
import { copyImageFile, copyImagePath, revealImage } from '../stores/imageActions'
import { library, reloadCurrentView, syncFavoritesItems } from '../stores/library'
import {
  favoritesEnabled,
  lightboxZoomMax,
  lightboxZoomMin,
  lightboxZoomStep,
  tagsEnabled,
  wheelAction,
} from '../stores/preferences'
import {
  fetchImageTagNames,
  fetchRootTags,
  saveImageTagNames,
  tagState,
} from '../stores/tags'
import { formatBytes, formatDate } from '../utils/format'
import { imageUrl } from '../utils/url'

const props = defineProps<{ items: ImageItem[]; rootId: number; index: number }>()
const emit = defineEmits<{
  (e: 'update:index', value: number): void
  (e: 'close'): void
}>()

const NAV_COOLDOWN_MS = 150
const FOCUSABLE_SELECTOR =
  'a[href], button:not([disabled]), textarea:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])'

const rootRef = ref<HTMLDivElement | null>(null)
const stageRef = ref<HTMLDivElement | null>(null)
const imgRef = ref<HTMLImageElement | null>(null)
const infoOpen = ref(false)
const scale = ref(1)
const tx = ref(0)
const ty = ref(0)
const dragging = ref(false)
const loading = ref(true)
const failed = ref(false)
const useThumbFallback = ref(false)
const naturalW = ref(0)
const naturalH = ref(0)
const baseW = ref(0)
const baseH = ref(0)
const copied = ref<'' | 'file' | 'path'>('')
const tagNames = ref<string[]>([])
const otherRootTags = ref<TagInfo[]>([])
const tagPickerOpen = ref(false)

// 当前会话中确认无法解码的图片，←/→ 切换时跳过它们
const failedKeys = new Set<string>()
let previouslyFocused: HTMLElement | null = null
let copiedTimer = 0

// 灯箱缩放上下限与步长由「设置 - 开发者选项」控制（修改后立即生效）
const zoomMin = computed(() => Math.max(0.05, lightboxZoomMin.value))
const zoomMaxLimit = computed(() => Math.max(zoomMin.value, lightboxZoomMax.value))
const zoomStep = computed(() => Math.max(1.01, lightboxZoomStep.value))
/** 重置视图时的缩放值：适配窗口（1×），但收敛到当前允许范围 */
function fitScale(): number {
  return Math.min(Math.max(1, zoomMin.value), zoomMaxLimit.value)
}

const current = computed<ImageItem | null>(() => props.items[props.index] ?? null)
/** 当前图片所属根目录（跨根目录搜索结果可能来自其他根） */
const itemRootId = computed(() => current.value?.rootId ?? props.rootId)
const itemKey = (item: ImageItem): string => `${item.rootId ?? props.rootId}:${item.rel}`
/** 包含文件版本信息的 key：文件在同路径被替换后，旧的失败记录自动失效。 */
const itemVersionKey = (item: ImageItem): string =>
  `${itemKey(item)}:${item.mtime}:${item.size}:${item.hasThumb ? 1 : 0}:${item.thumbVersion}`
const tagSavingCounts = reactive(new Map<string, number>())
const tagSaving = computed(() => {
  const item = current.value
  return item ? (tagSavingCounts.get(itemKey(item)) ?? 0) > 0 : false
})
let tagNamesSeq = 0
function isCurrentItem(key: string): boolean {
  return current.value !== null && itemKey(current.value) === key
}
const fav = computed(() =>
  current.value ? isFavorite(itemRootId.value, current.value.rel) : false,
)
const tagOptions = computed<TagInfo[]>(() =>
  tagState.rootId === itemRootId.value ? tagState.tags : otherRootTags.value,
)
const origSrc = computed(() =>
  current.value ? imageUrl(itemRootId.value, current.value.rel, 'orig', current.value.mtime) : '',
)
const thumbSrc = computed(() =>
  current.value
    ? imageUrl(itemRootId.value, current.value.rel, 'thumb', current.value.thumbVersion)
    : '',
)
const src = computed(() => (useThumbFallback.value ? thumbSrc.value : origSrc.value))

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
  if (useThumbFallback.value) return '缓存缩略图'
  return item.hasThumb ? '已缓存' : '未缓存 · 原图'
})

async function refreshCurrentMeta(): Promise<void> {
  const item = current.value
  if (!item || !tagsEnabled.value) {
    tagNamesSeq++
    tagNames.value = []
    otherRootTags.value = []
    return
  }
  const rid = item.rootId ?? props.rootId
  const key = itemKey(item)
  const seq = ++tagNamesSeq
  // 当前图片属于其他根目录时，单独读取该根的标签列表
  if (tagState.rootId !== rid) {
    const tags = await fetchRootTags(rid)
    if (seq === tagNamesSeq && isCurrentItem(key)) otherRootTags.value = tags
  } else {
    otherRootTags.value = []
  }
  const names = await fetchImageTagNames(rid, item.rel)
  if (seq === tagNamesSeq && isCurrentItem(key)) tagNames.value = names
}

async function toggleFav(): Promise<void> {
  const item = current.value
  if (!item || !favoritesEnabled.value) return
  const rid = item.rootId ?? props.rootId
  const result = await toggleFavorite(rid, item.rel)
  if (result === null) return
  if (rid === library.activeRootId && library.view === 'favorites') syncFavoritesItems()
}

async function onTagNamesChange(): Promise<void> {
  const item = current.value
  if (!item) return
  const rid = item.rootId ?? props.rootId
  const key = itemKey(item)
  const seq = ++tagNamesSeq
  const names = [...tagNames.value]
  tagSavingCounts.set(key, (tagSavingCounts.get(key) ?? 0) + 1)
  try {
    const ok = await saveImageTagNames(rid, item.rel, names)
    if (!ok) {
      const refreshed = await fetchImageTagNames(rid, item.rel)
      if (seq === tagNamesSeq && isCurrentItem(key)) tagNames.value = refreshed
      return
    }
    const refreshed = await fetchImageTagNames(rid, item.rel)
    if (seq === tagNamesSeq && isCurrentItem(key)) tagNames.value = refreshed
    if (isCurrentItem(key) && tagState.rootId !== rid) {
      const tags = await fetchRootTags(rid)
      if (seq === tagNamesSeq && isCurrentItem(key)) otherRootTags.value = tags
    }
    if (rid === library.activeRootId && library.view === 'tag') void reloadCurrentView()
  } finally {
    const remaining = (tagSavingCounts.get(key) ?? 1) - 1
    if (remaining > 0) tagSavingCounts.set(key, remaining)
    else tagSavingCounts.delete(key)
  }
}

function resetView(): void {
  scale.value = fitScale()
  tx.value = 0
  ty.value = 0
  dragging.value = false
  loading.value = true
  failed.value = false
  useThumbFallback.value = false
  naturalW.value = 0
  naturalH.value = 0
  baseW.value = 0
  baseH.value = 0
  dragPointerId = -1
}

function resetTransform(): void {
  scale.value = fitScale()
  tx.value = 0
  ty.value = 0
  dragging.value = false
  dragPointerId = -1
}

function clampPan(): void {
  if (scale.value <= 1.0001) {
    tx.value = 0
    ty.value = 0
    return
  }
  const stage = stageRef.value
  // 信息面板展开 / 窗口缩放会改变图片的基础显示尺寸，优先读取实时尺寸
  const img = imgRef.value
  const w = img && img.clientWidth > 0 ? img.clientWidth : baseW.value
  const h = img && img.clientHeight > 0 ? img.clientHeight : baseH.value
  if (!stage || w <= 0 || h <= 0) return
  const rect = stage.getBoundingClientRect()
  const maxX = Math.max(0, (w * scale.value - rect.width) / 2)
  const maxY = Math.max(0, (h * scale.value - rect.height) / 2)
  tx.value = Math.min(maxX, Math.max(-maxX, tx.value))
  ty.value = Math.min(maxY, Math.max(-maxY, ty.value))
}

function onImgLoad(event: Event): void {
  const img = event.target as HTMLImageElement
  naturalW.value = img.naturalWidth
  naturalH.value = img.naturalHeight
  baseW.value = img.clientWidth
  baseH.value = img.clientHeight
  loading.value = false
  failed.value = false
  clampPan()
}

function onImgError(): void {
  const item = current.value
  if (!useThumbFallback.value) {
    // 浏览器/WebView 无法直接解码原图（如 TIFF/TGA 等）：尝试降级到缓存缩略图
    if (item && !item.hasThumb) {
      if (item) failedKeys.add(itemVersionKey(item))
      loading.value = false
      failed.value = true
      return
    }
    useThumbFallback.value = true
    loading.value = true
  } else {
    if (item) failedKeys.add(itemVersionKey(item))
    loading.value = false
    failed.value = true
  }
}

/** 以中心为锚点按倍率缩放（对齐 image_browser） */
function applyZoom(factor: number): void {
  const next = Math.min(zoomMaxLimit.value, Math.max(zoomMin.value, scale.value * factor))
  if (Math.abs(next - scale.value) < 0.0001) return
  scale.value = next
  clampPan()
}

function zoomBy(factor: number): void {
  applyZoom(factor)
}

// 滚轮：zoom 模式缩放（中心锚点）；navigate 模式节流翻页
let navCooldownAt = 0
function onWheel(event: WheelEvent): void {
  if (wheelAction.value === 'navigate') {
    const now = Date.now()
    if (now - navCooldownAt < NAV_COOLDOWN_MS) return
    if (event.deltaY === 0) return
    navCooldownAt = now
    go(event.deltaY > 0 ? 1 : -1)
    return
  }
  if (event.deltaY === 0) return
  zoomBy(event.deltaY > 0 ? 1 / zoomStep.value : zoomStep.value)
}

let dragPointerId = -1
let dragStartX = 0
let dragStartY = 0
let dragStartTx = 0
let dragStartTy = 0

function onPointerDown(event: PointerEvent): void {
  if (event.button !== 0 || scale.value <= 1.001) return
  dragging.value = true
  dragPointerId = event.pointerId
  dragStartX = event.clientX
  dragStartY = event.clientY
  dragStartTx = tx.value
  dragStartTy = ty.value
  ;(event.currentTarget as HTMLElement).setPointerCapture(event.pointerId)
}

function onPointerMove(event: PointerEvent): void {
  if (!dragging.value || event.pointerId !== dragPointerId) return
  tx.value = dragStartTx + (event.clientX - dragStartX)
  ty.value = dragStartTy + (event.clientY - dragStartY)
  clampPan()
}

function onPointerUp(event: PointerEvent): void {
  if (event.pointerId !== dragPointerId) return
  dragging.value = false
  dragPointerId = -1
}

/** 切换图片：到首尾即停（不循环回绕），自动跳过本次会话中无法解码的图片 */
function go(delta: number): void {
  const count = props.items.length
  if (count <= 1) return
  let candidate = props.index + delta
  while (candidate >= 0 && candidate < count) {
    const item = props.items[candidate]
    if (item && !failedKeys.has(itemVersionKey(item))) {
      if (candidate !== props.index) emit('update:index', candidate)
      return
    }
    candidate += delta
  }
}

function onBackdropClick(): void {
  emit('close')
}

// 相邻原图预载：不再相邻的项显式取消在途请求
const preloads = new Map<string, HTMLImageElement>()
function preloadNeighbors(): void {
  const count = props.items.length
  const want = new Map<string, ImageItem>()
  if (count > 1) {
    for (const delta of [1, -1]) {
      const item = props.items[props.index + delta]
      if (!item) continue
      const key = itemVersionKey(item)
      if (current.value && key === itemVersionKey(current.value)) continue
      if (failedKeys.has(key)) continue
      want.set(key, item)
    }
  }
  for (const [key, img] of preloads) {
    if (!want.has(key)) {
      try {
        img.src = ''
      } catch {
        // ignore
      }
      preloads.delete(key)
    }
  }
  for (const [key, item] of want) {
    if (preloads.has(key)) continue
    const img = new Image()
    img.decoding = 'async'
    try {
      ;(img as HTMLImageElement & { fetchPriority?: string }).fetchPriority = 'low'
    } catch {
      // ignore
    }
    img.src = imageUrl(item.rootId ?? props.rootId, item.rel, 'orig', item.mtime)
    preloads.set(key, img)
  }
}

function cancelPreload(): void {
  for (const img of preloads.values()) {
    try {
      img.src = ''
    } catch {
      // ignore
    }
  }
  preloads.clear()
}

function flashCopied(kind: 'file' | 'path'): void {
  copied.value = kind
  window.clearTimeout(copiedTimer)
  copiedTimer = window.setTimeout(() => {
    copied.value = ''
  }, 1600)
}

async function copyFile(): Promise<void> {
  const item = current.value
  if (!item) return
  if (await copyImageFile(itemRootId.value, item.rel)) flashCopied('file')
}

async function copyPath(): Promise<void> {
  const item = current.value
  if (!item) return
  if (await copyImagePath(itemRootId.value, item.rel)) flashCopied('path')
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
      else void copyFile()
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

watch(
  () => [props.index, current.value?.rel, current.value?.rootId, current.value?.mtime] as const,
  () => {
    resetView()
    const item = current.value
    if (item && failedKeys.has(itemVersionKey(item))) {
      loading.value = false
      failed.value = true
    }
    preloadNeighbors()
    void refreshCurrentMeta()
  },
)

// 信息面板展开 / 收起会改变舞台宽度，重新校正放大后的平移边界
watch(infoOpen, () => {
  void nextTick(clampPan)
})

// 开发者选项中的灯箱缩放参数变化时，把当前缩放收敛回允许范围
watch([zoomMin, zoomMaxLimit], () => {
  const clamped = Math.min(zoomMaxLimit.value, Math.max(zoomMin.value, scale.value))
  if (Math.abs(clamped - scale.value) > 0.0001) {
    scale.value = clamped
    clampPan()
  }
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
      aria-label="图片预览"
      tabindex="-1"
    >
      <header class="lb-top">
        <div class="lb-title">
          <span class="lb-name" :title="current?.rel">{{ current?.name }}</span>
          <span class="lb-count">{{ index + 1 }} / {{ items.length }}</span>
        </div>
        <div class="lb-top-actions">
          <el-tooltip
            v-if="favoritesEnabled"
            :content="fav ? '取消收藏 (S)' : '收藏 (S)'"
            placement="bottom"
            :show-after="250"
          >
            <button
              class="lb-icon-btn fav-btn"
              :class="{ active: fav }"
              :aria-label="fav ? '取消收藏' : '收藏'"
              :aria-pressed="fav"
              @click="toggleFav"
            >
              <Star :size="18" :fill="fav ? 'currentColor' : 'none'" />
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
                :disabled="tagSaving"
                placeholder="选择或输入标签"
                class="lb-tag-select"
                @change="onTagNamesChange"
              >
                <el-option
                  v-for="tag in tagOptions"
                  :key="tag.id"
                  :label="tag.name"
                  :value="tag.name"
                />
              </el-select>
              <p class="lb-tag-tip">输入新名称后回车创建</p>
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
          <el-tooltip
            :content="copied === 'file' ? '已复制原文件' : '复制原文件 (Ctrl+C)'"
            placement="bottom"
            :show-after="250"
          >
            <button
              class="lb-icon-btn"
              :class="{ copied: copied === 'file' }"
              aria-label="复制原文件"
              @click="copyFile"
            >
              <Files :size="18" />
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
              @click="copyPath"
            >
              <Link2 :size="18" />
            </button>
          </el-tooltip>
          <el-tooltip content="在资源管理器中显示" placement="bottom" :show-after="250">
            <button class="lb-icon-btn" aria-label="在资源管理器中显示" @click="reveal">
              <FolderOpen :size="18" />
            </button>
          </el-tooltip>
          <el-tooltip content="关闭 (Esc)" placement="bottom" :show-after="250">
            <button class="lb-icon-btn" aria-label="关闭" @click="emit('close')">
              <X :size="20" />
            </button>
          </el-tooltip>
        </div>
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
          title="上一张 (←)"
          aria-label="上一张"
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
            draggable="false"
          />
          <img
            ref="imgRef"
            :key="src"
            class="lb-img"
            :class="{ 'is-loading': loading }"
            :src="src"
            :alt="current.name"
            draggable="false"
            :style="{ transform: `translate(${tx}px, ${ty}px) scale(${scale})` }"
            @load="onImgLoad"
            @error="onImgError"
          />
        </div>

        <div v-if="loading && !failed" class="lb-loading">
          <span class="spinner"></span>
          <span>{{ useThumbFallback ? '加载缩略图中' : '加载原图中' }}</span>
        </div>

        <div v-if="failed" class="lb-failed">
          <ImageOff :size="40" />
          <p>无法显示这张图片</p>
          <span>当前环境无法直接解码该格式</span>
        </div>

        <button
          v-if="index < items.length - 1"
          class="lb-nav lb-next"
          title="下一张 (→)"
          aria-label="下一张"
          @click="go(1)"
        >
          <ChevronRight :size="28" />
        </button>

        <div v-if="useThumbFallback && !failed && !loading" class="lb-notice">
          <Info :size="14" />
          <span>已显示缓存缩略图</span>
        </div>

        <div class="lb-controls">
          <el-tooltip content="缩小 (-)" placement="top" :show-after="300">
            <button class="lb-icon-btn" aria-label="缩小" @click="zoomBy(1 / zoomStep)">
              <ZoomOut :size="18" />
            </button>
          </el-tooltip>
          <el-tooltip content="重置缩放 (0)" placement="top" :show-after="300">
            <button class="lb-zoom" @click="resetTransform">{{ Math.round(scale * 100) }}%</button>
          </el-tooltip>
          <el-tooltip content="放大 (+)" placement="top" :show-after="300">
            <button class="lb-icon-btn" aria-label="放大" @click="zoomBy(zoomStep)">
              <ZoomIn :size="18" />
            </button>
          </el-tooltip>
          <span class="lb-sep"></span>
          <el-tooltip content="适应窗口" placement="top" :show-after="300">
            <button class="lb-icon-btn" aria-label="适应窗口" @click="resetTransform">
              <RotateCcw :size="17" />
            </button>
          </el-tooltip>
        </div>

        <div class="lb-hint">
          <kbd>←</kbd><kbd>→</kbd> 切换 · <kbd>Esc</kbd> 关闭 · 滚轮{{ wheelAction === 'navigate' ? '翻页' : '缩放' }} · 双击复位 ·
          <kbd>I</kbd> 信息 · <kbd>Ctrl+C</kbd> 复制原文件
        </div>

        </div>

        <aside v-if="infoOpen && current" class="lb-info" @click.stop @wheel.stop>
          <h3>图片信息</h3>
          <dl>
            <dt>文件名</dt>
            <dd :title="current.name">{{ current.name }}</dd>
            <dt>相对路径</dt>
            <dd :title="current.rel">{{ current.rel }}</dd>
            <dt>尺寸</dt>
            <dd>{{ dimsText }}</dd>
            <dt>格式</dt>
            <dd>{{ current.ext.toUpperCase() }}</dd>
            <dt>大小</dt>
            <dd>{{ formatBytes(current.size) }}</dd>
            <dt>修改时间</dt>
            <dd>{{ formatDate(current.mtime) }}</dd>
            <dt>缩略图</dt>
            <dd>{{ thumbStateText }}</dd>
            <template v-if="favoritesEnabled">
              <dt>收藏</dt>
              <dd>{{ fav ? '已收藏' : '未收藏' }}</dd>
            </template>
            <template v-if="tagsEnabled">
              <dt>标签</dt>
              <dd>{{ tagNames.length ? tagNames.join('、') : '无' }}</dd>
            </template>
          </dl>
        </aside>
      </div>
    </div>
  </Teleport>
</template>
