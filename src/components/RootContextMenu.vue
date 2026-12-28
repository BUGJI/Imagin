<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import {
  FolderOpen,
  Pencil,
  Pin,
  RefreshCcw,
  RefreshCw,
  RotateCcw,
  Trash2,
} from 'lucide-vue-next'

import type { RootInfo } from '../api/types'
import { t } from '../i18n'
import { job } from '../stores/job'
import {
  openRootFolder,
  promptRenameRoot,
  recheckRootPath,
  startRootUpdate,
} from '../stores/rootActions'
import { isRootPinned, rootDisplayName, toggleRootPinned } from '../stores/rootPrefs'
import { toast } from '../stores/toast'

const props = defineProps<{ x: number; y: number; root: RootInfo }>()
const emit = defineEmits<{
  (e: 'close'): void
  (e: 'remove', root: RootInfo): void
  (e: 'rebuild', root: RootInfo): void
}>()

const menuRef = ref<HTMLDivElement | null>(null)
const pos = ref({ left: props.x, top: props.y })
const ready = ref(false)

const pinned = computed(() => isRootPinned(props.root.path))
const displayName = computed(() => rootDisplayName(props.root))
const unavailable = computed(() => props.root.available === false)
const jobRunningRoot = computed(() => job.running?.rootId === props.root.id)
const jobBusy = computed(() => job.running !== null || job.queue.length > 0)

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

function closeThen(action: () => void): void {
  close()
  window.setTimeout(action, 0)
}

function onRename(): void {
  closeThen(() => {
    void promptRenameRoot(props.root)
  })
}

function onTogglePin(): void {
  const next = toggleRootPinned(props.root.path)
  toast.info(
    next
      ? t('rootMenu.pinned', { name: displayName.value })
      : t('rootMenu.unpinned', { name: displayName.value }),
  )
  close()
}

function onOpenFolder(): void {
  closeThen(() => {
    void openRootFolder(props.root)
  })
}

function onUpdate(): void {
  if (jobRunningRoot.value || unavailable.value) return
  startRootUpdate(props.root)
  close()
}

function onRebuild(): void {
  if (jobBusy.value || unavailable.value) return
  close()
  emit('rebuild', props.root)
}

function onRecheck(): void {
  closeThen(() => {
    void recheckRootPath(props.root)
  })
}

function onRemove(): void {
  if (jobRunningRoot.value) return
  close()
  emit('remove', props.root)
}

function onPointerDown(event: PointerEvent): void {
  const el = menuRef.value
  if (el && event.target instanceof Node && el.contains(event.target)) return
  close()
}

function enabledItems(): HTMLElement[] {
  return Array.from(
    menuRef.value?.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)') ?? [],
  )
}

function moveFocus(delta: number): void {
  const items = enabledItems()
  if (items.length === 0) return
  const current = items.indexOf(document.activeElement as HTMLElement)
  const next = (current + delta + items.length) % items.length
  items[next]?.focus()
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

onMounted(() => {
  previouslyFocused = document.activeElement instanceof HTMLElement ? document.activeElement : null
  place()
  enabledItems()[0]?.focus()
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
  // 关闭菜单后把焦点还给触发它的条目；若紧接着打开了弹窗（重命名/移除确认）则不抢焦点
  window.setTimeout(() => {
    if (!previouslyFocused?.isConnected) return
    if (document.querySelector('.el-overlay')) return
    previouslyFocused.focus({ preventScroll: true })
  }, 0)
})
</script>

<template>
  <Teleport to="body">
    <div
      ref="menuRef"
      class="ctx-menu"
      role="menu"
      :aria-label="t('rootMenu.aria')"
      :style="{
        left: `${pos.left}px`,
        top: `${pos.top}px`,
        visibility: ready ? 'visible' : 'hidden',
      }"
      @contextmenu.prevent
    >
      <button type="button" role="menuitem" class="ctx-item" @click="onRename">
        <Pencil :size="15" />
        <span>{{ t('rootMenu.rename') }}</span>
      </button>
      <button type="button" role="menuitem" class="ctx-item" @click="onTogglePin">
        <Pin :size="15" :fill="pinned ? 'currentColor' : 'none'" />
        <span>{{ pinned ? t('common.unpin') : t('common.pin') }}</span>
      </button>

      <div class="ctx-sep" role="separator"></div>
      <button type="button" role="menuitem" class="ctx-item" @click="onOpenFolder">
        <FolderOpen :size="15" />
        <span>{{ t('common.openInExplorer') }}</span>
      </button>
      <button
        type="button"
        role="menuitem"
        class="ctx-item"
        :disabled="unavailable || jobRunningRoot"
        @click="onUpdate"
      >
        <RefreshCw :size="15" />
        <span>{{ t('common.updateIndex') }}</span>
        <kbd v-if="jobRunningRoot" class="ctx-key">{{ t('rootMenu.inProgress') }}</kbd>
      </button>
      <button
        type="button"
        role="menuitem"
        class="ctx-item"
        :disabled="unavailable || jobBusy"
        @click="onRebuild"
      >
        <RotateCcw :size="15" />
        <span>{{ t('rootMenu.rebuild') }}</span>
      </button>
      <button
        v-if="unavailable"
        type="button"
        role="menuitem"
        class="ctx-item"
        @click="onRecheck"
      >
        <RefreshCcw :size="15" />
        <span>{{ t('common.recheckPath') }}</span>
      </button>

      <div class="ctx-sep" role="separator"></div>
      <button
        type="button"
        role="menuitem"
        class="ctx-item danger"
        :disabled="jobRunningRoot"
        @click="onRemove"
      >
        <Trash2 :size="15" />
        <span>{{ t('common.removeFolder') }}…</span>
      </button>
    </div>
  </Teleport>
</template>
