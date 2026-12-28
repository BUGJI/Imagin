<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import {
  Eye,
  Files,
  FolderOpen,
  Link2,
  Star,
} from 'lucide-vue-next'

import type { ImageItem } from '../api/types'
import { t } from '../i18n'
import { toggleFavoriteAndSync } from '../stores/coordinator'
import { isFavorite } from '../stores/favorites'
import {
  copyImageFile,
  copyImagePath,
  revealImage,
} from '../stores/imageActions'
import { favoritesEnabled } from '../stores/preferences'

const props = defineProps<{ x: number; y: number; rootId: number; item: ImageItem; index: number }>()
const emit = defineEmits<{ (e: 'close'): void; (e: 'open', index: number): void }>()

const menuRef = ref<HTMLDivElement | null>(null)
const pos = ref({ left: props.x, top: props.y })
const ready = ref(false)

const fav = computed(() => isFavorite(props.rootId, props.item.rel))
const showFav = computed(() => favoritesEnabled.value)

let previouslyFocused: HTMLElement | null = null

function place(): void {
  const el = menuRef.value
  if (!el) return
  const rect = el.getBoundingClientRect()
  const margin = 8
  const left = Math.max(margin, Math.min(props.x, window.innerWidth - rect.width - margin))
  const top = Math.max(margin, Math.min(props.y, window.innerHeight - rect.height - margin))
  pos.value = { left, top }
  ready.value = true
}

function close(): void {
  emit('close')
}

function onOpen(): void {
  emit('open', props.index)
  close()
}

async function onToggleFav(): Promise<void> {
  await toggleFavoriteAndSync(props.rootId, props.item.rel)
  close()
}

async function onCopyFile(): Promise<void> {
  await copyImageFile(props.rootId, props.item.rel)
  close()
}

async function onCopyPath(): Promise<void> {
  await copyImagePath(props.rootId, props.item.rel)
  close()
}

async function onReveal(): Promise<void> {
  await revealImage(props.rootId, props.item.rel)
  close()
}

function onPointerDown(event: PointerEvent): void {
  const el = menuRef.value
  if (el && event.target instanceof Node && el.contains(event.target)) return
  close()
}

function onWindowKeyDown(event: KeyboardEvent): void {
  if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    close()
    return
  }
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault()
    moveFocus(event.key === 'ArrowDown' ? 1 : -1)
    return
  }
  if (event.key === 'Tab') close()
}

function onWindowScroll(event: Event): void {
  const el = menuRef.value
  if (el && event.target instanceof Node && el.contains(event.target)) return
  close()
}

function moveFocus(delta: number): void {
  const items = Array.from(
    menuRef.value?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [],
  )
  if (items.length === 0) return
  const current = items.indexOf(document.activeElement as HTMLElement)
  const next = (current + delta + items.length) % items.length
  items[next]?.focus()
}

onMounted(() => {
  previouslyFocused = document.activeElement instanceof HTMLElement ? document.activeElement : null
  place()
  menuRef.value?.querySelector<HTMLElement>('[role="menuitem"]')?.focus()
  window.addEventListener('pointerdown', onPointerDown, true)
  window.addEventListener('keydown', onWindowKeyDown, true)
  window.addEventListener('resize', close)
  window.addEventListener('blur', close)
  window.addEventListener('wheel', close, { capture: true, passive: true })
  window.addEventListener('scroll', onWindowScroll, true)
})

onBeforeUnmount(() => {
  window.removeEventListener('pointerdown', onPointerDown, true)
  window.removeEventListener('keydown', onWindowKeyDown, true)
  window.removeEventListener('resize', close)
  window.removeEventListener('blur', close)
  window.removeEventListener('wheel', close, true)
  window.removeEventListener('scroll', onWindowScroll, true)
  // 关闭菜单后把焦点还给触发它的卡片
  if (previouslyFocused?.isConnected) previouslyFocused.focus({ preventScroll: true })
})
</script>

<template>
  <Teleport to="body">
    <div
      ref="menuRef"
      class="ctx-menu"
      role="menu"
      :aria-label="t('imageMenu.aria')"
      :style="{
        left: `${pos.left}px`,
        top: `${pos.top}px`,
        visibility: ready ? 'visible' : 'hidden',
      }"
      @contextmenu.prevent
    >
      <button type="button" role="menuitem" class="ctx-item" @click="onOpen">
        <Eye :size="15" />
        <span>{{ t('imageMenu.preview') }}</span>
        <kbd class="ctx-key">Enter</kbd>
      </button>

      <template v-if="showFav">
        <div class="ctx-sep" role="separator"></div>
        <button type="button" role="menuitem" class="ctx-item" @click="onToggleFav">
          <Star
            :size="15"
            class="ctx-star"
            :class="{ active: fav }"
            :fill="fav ? 'currentColor' : 'none'"
          />
          <span>{{ fav ? t('common.favoriteRemove') : t('common.favoriteAdd') }}</span>
          <kbd class="ctx-key">S</kbd>
        </button>
      </template>

      <div class="ctx-sep" role="separator"></div>
      <button type="button" role="menuitem" class="ctx-item" @click="onCopyFile">
        <Files :size="15" />
        <span>{{ t('common.copyFile') }}</span>
        <kbd class="ctx-key">Ctrl+C</kbd>
      </button>
      <button type="button" role="menuitem" class="ctx-item" @click="onCopyPath">
        <Link2 :size="15" />
        <span>{{ t('common.copyFullPath') }}</span>
        <kbd class="ctx-key">Ctrl+Shift+C</kbd>
      </button>
      <button type="button" role="menuitem" class="ctx-item" @click="onReveal">
        <FolderOpen :size="15" />
        <span>{{ t('common.revealInExplorer') }}</span>
      </button>
    </div>
  </Teleport>
</template>
