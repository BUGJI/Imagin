<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'

import type { ImageItem } from '../api/types'
import { useMasonry, type LayoutBox } from '../composables/useMasonry'
import { imageItems, library } from '../stores/library'
import {
  cardExtMode,
  cardNameMode,
  favoriteButtonMode,
  imageBufferLazy,
  imagePreload,
  imageTallCap,
  itemZoom,
  viewMode,
} from '../stores/preferences'
import ImageCard from './ImageCard.vue'
import ImageContextMenu from './ImageContextMenu.vue'

const props = defineProps<{ rootId: number }>()
const emit = defineEmits<{ (e: 'open', index: number): void }>()

const GAP = 10
const SCROLL_IDLE_MS = 180

const viewport = ref<HTMLDivElement | null>(null)
const containerWidth = ref(1200)
const viewportHeight = ref(800)
const scrollTop = ref(0)
// 滚动进行中：只有严格可视区内的卡片立即请求图片，缓冲区等停止滚动后再加载
const scrolling = ref(false)

const items = computed<ImageItem[]>(() => imageItems.value)
const { layout } = useMasonry(items, viewMode, containerWidth, itemZoom, imageTallCap, GAP)

// 漫游 tabindex：网格只保留一个 Tab 停靠点，方向键在卡片间移动焦点
const focusIndex = ref(0)
const menu = ref<{ x: number; y: number; index: number } | null>(null)

interface VisibleEntry {
  item: ImageItem
  box: LayoutBox
  index: number
  strict: boolean
}

const visible = computed<VisibleEntry[]>(() => {
  const { boxes, maxH } = layout.value
  const list = items.value
  const count = boxes.length
  const height = viewportHeight.value
  if (count === 0 || height <= 0) return []

  const top = scrollTop.value
  const bottom = top + height
  // 视口上下各提前多远渲染卡片（开发者选项中的「预加载距离」）
  const overscan = Math.max(0, imagePreload.value)
  const threshold = top - overscan

  // 卡片 y 坐标单调不减：二分找到第一张可能在视野（含缓冲）内的卡片
  let lo = 0
  let hi = count
  while (lo < hi) {
    const mid = (lo + hi) >> 1
    if (boxes[mid]!.y + maxH < threshold) lo = mid + 1
    else hi = mid
  }

  const entries: VisibleEntry[] = []
  for (let i = lo; i < count; i++) {
    const box = boxes[i]!
    if (box.y > bottom + overscan) break
    if (box.y + box.h >= threshold) {
      entries.push({
        item: list[i]!,
        box,
        index: i,
        strict: box.y < bottom && box.y + box.h > top,
      })
    }
  }
  return entries
})

// 当前焦点卡片若因虚拟滚动不在 DOM 中，则让第一张可见卡片成为 Tab 停靠点
const tabbableIndex = computed(() => {
  const entries = visible.value
  if (entries.length === 0) return focusIndex.value
  if (entries.some((entry) => entry.index === focusIndex.value)) return focusIndex.value
  return entries[0]!.index
})

let resizeObserver: ResizeObserver | null = null
let raf = 0
let idleTimer = 0

function onScroll(): void {
  scrolling.value = true
  window.clearTimeout(idleTimer)
  idleTimer = window.setTimeout(() => {
    scrolling.value = false
  }, SCROLL_IDLE_MS)

  if (raf) return
  raf = requestAnimationFrame(() => {
    raf = 0
    const el = viewport.value
    if (el) scrollTop.value = el.scrollTop
  })
}

function measure(): void {
  const el = viewport.value
  if (!el) return
  const style = getComputedStyle(el)
  const padX = parseFloat(style.paddingLeft) + parseFloat(style.paddingRight)
  const padY = parseFloat(style.paddingTop) + parseFloat(style.paddingBottom)
  containerWidth.value = Math.max(1, el.clientWidth - padX)
  viewportHeight.value = Math.max(1, el.clientHeight - padY)
}

function scrollToTop(): void {
  scrollTop.value = 0
  if (viewport.value) viewport.value.scrollTop = 0
}

/** 把指定索引的卡片滚动到可见位置（灯箱关闭后回到当前图）。 */
function scrollToIndex(index: number): void {
  const el = viewport.value
  const box = layout.value.boxes[index]
  if (!el || !box) return
  focusIndex.value = index
  const top = el.scrollTop
  const bottom = top + viewportHeight.value
  const margin = 16
  let next: number | null = null
  if (box.h >= viewportHeight.value - margin * 2) {
    // 卡片比视口还高时优先对齐顶部
    if (box.y < top + margin || box.y > bottom - margin) next = Math.max(0, box.y - margin)
  } else if (box.y < top + margin) {
    next = Math.max(0, box.y - margin)
  } else if (box.y + box.h > bottom - margin) {
    next = Math.max(0, box.y + box.h - viewportHeight.value + margin)
  }
  if (next !== null) {
    el.scrollTo({ top: next })
    scrollTop.value = next
  }
}

/** 聚焦到指定索引的卡片（必要时先滚动使虚拟列表渲染它）。 */
async function focusCard(index: number): Promise<void> {
  const count = items.value.length
  if (count === 0) return
  const target = Math.min(count - 1, Math.max(0, index))
  focusIndex.value = target
  scrollToIndex(target)
  await nextTick()
  const el = viewport.value?.querySelector<HTMLElement>(`.image-card[data-index="${target}"]`)
  el?.focus({ preventScroll: true })
}

/** 根据几何位置计算方向键 / Home / End / PageUp / PageDown 应移动到的卡片索引。 */
function findTargetIndex(index: number, key: string): number | null {
  const { boxes, cols, colW } = layout.value
  const box = boxes[index]
  if (!box) return null
  const count = boxes.length
  if (key === 'Home') return 0
  if (key === 'End') return count - 1

  const sameColumn = (candidate: LayoutBox): boolean => Math.abs(candidate.x - box.x) < 1
  const centerY = box.y + box.h / 2

  if (key === 'ArrowLeft' || key === 'ArrowRight') {
    const col = Math.round(box.x / (colW + GAP))
    const targetCol = col + (key === 'ArrowLeft' ? -1 : 1)
    if (targetCol < 0 || targetCol >= cols) return null
    const targetX = targetCol * (colW + GAP)
    let best = -1
    let bestDist = Infinity
    for (let i = 0; i < count; i++) {
      const candidate = boxes[i]!
      if (Math.abs(candidate.x - targetX) > 1) continue
      const dist = Math.abs(candidate.y + candidate.h / 2 - centerY)
      if (dist < bestDist) {
        bestDist = dist
        best = i
      }
    }
    return best >= 0 ? best : null
  }

  if (key === 'ArrowUp' || key === 'ArrowDown') {
    if (key === 'ArrowDown') {
      for (let i = index + 1; i < count; i++) {
        if (sameColumn(boxes[i]!)) return i
      }
    } else {
      for (let i = index - 1; i >= 0; i--) {
        if (sameColumn(boxes[i]!)) return i
      }
    }
    return null
  }

  if (key === 'PageUp' || key === 'PageDown') {
    const targetY = box.y + (key === 'PageDown' ? 1 : -1) * viewportHeight.value * 0.85
    let best = -1
    let bestDist = Infinity
    for (let i = 0; i < count; i++) {
      const candidate = boxes[i]!
      if (!sameColumn(candidate)) continue
      const dist = Math.abs(candidate.y - targetY)
      if (dist < bestDist) {
        bestDist = dist
        best = i
      }
    }
    return best >= 0 && best !== index ? best : null
  }

  return null
}

function onCardMove(key: string, index: number): void {
  const target = findTargetIndex(index, key)
  if (target === null || target === index) return
  void focusCard(target)
}

function onCardFocus(index: number): void {
  focusIndex.value = index
}

function openCard(index: number): void {
  focusIndex.value = index
  menu.value = null
  emit('open', index)
}

function openMenu(event: MouseEvent, index: number): void {
  focusIndex.value = index
  // 先聚焦卡片，右键菜单关闭后焦点可以回到它
  const card = viewport.value?.querySelector<HTMLElement>(`.image-card[data-index="${index}"]`)
  card?.focus({ preventScroll: true })
  menu.value = { x: event.clientX, y: event.clientY, index }
}

function closeMenu(): void {
  menu.value = null
}

watch(
  () => [props.rootId, library.query, library.folder] as const,
  () => {
    scrollToTop()
    focusIndex.value = 0
    menu.value = null
  },
)

watch(
  () => items.value.length,
  (length) => {
    if (focusIndex.value >= length) focusIndex.value = length > 0 ? length - 1 : 0
  },
)

onMounted(() => {
  measure()
  const el = viewport.value
  if (!el) return
  scrollTop.value = el.scrollTop
  resizeObserver = new ResizeObserver(() => measure())
  resizeObserver.observe(el)
})

onBeforeUnmount(() => {
  if (raf) cancelAnimationFrame(raf)
  window.clearTimeout(idleTimer)
  resizeObserver?.disconnect()
  resizeObserver = null
})

defineExpose({ scrollToIndex })
</script>

<template>
  <div ref="viewport" class="grid-viewport" @scroll.passive="onScroll">
    <div
      class="grid-canvas"
      :class="[`name-${cardNameMode}`, `ext-${cardExtMode}`, `fav-${favoriteButtonMode}`]"
      :style="{ height: `${layout.totalHeight}px` }"
    >
      <ImageCard
        v-for="entry in visible"
        :key="`${entry.item.rootId ?? props.rootId}:${entry.item.rel}:${entry.item.mtime}:${entry.item.hasThumb ? 1 : 0}:${entry.item.thumbVersion}`"
        :item="entry.item"
        :root-id="entry.item.rootId ?? props.rootId"
        :index="entry.index"
        :eager="!imageBufferLazy || !scrolling || entry.strict"
        :tabbable="entry.index === tabbableIndex"
        :style="{
          width: `${entry.box.w}px`,
          height: `${entry.box.h}px`,
          transform: `translate3d(${entry.box.x}px, ${entry.box.y}px, 0)`,
        }"
        @open="openCard"
        @move="onCardMove"
        @context="openMenu"
        @focus="onCardFocus(entry.index)"
      />
    </div>

    <ImageContextMenu
      v-if="menu && items[menu.index]"
      :x="menu.x"
      :y="menu.y"
      :root-id="items[menu.index]!.rootId ?? props.rootId"
      :item="items[menu.index]!"
      :index="menu.index"
      @close="closeMenu"
      @open="openCard"
    />
  </div>
</template>
