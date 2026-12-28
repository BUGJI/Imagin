<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { Copy, Minus, Square, X } from 'lucide-vue-next'

import { t } from '../i18n'

const win = getCurrentWindow()
const maximized = ref(false)
let unlistenResized: (() => void) | null = null
let unmounted = false

async function syncMaximized(): Promise<void> {
  try {
    const value = await win.isMaximized()
    if (!unmounted) maximized.value = value
  } catch (err) {
    console.error('Failed to read maximized state', err)
  }
}

function onMinimize(): void {
  void win.minimize().catch((err) => console.error('Failed to minimize window', err))
}

function onToggleMaximize(): void {
  void win
    .toggleMaximize()
    .then(syncMaximized)
    .catch((err) => console.error('Failed to toggle maximize', err))
}

function onClose(): void {
  void win.close().catch((err) => console.error('Failed to close window', err))
}

onMounted(() => {
  void syncMaximized()
  win
    .onResized(() => {
      void syncMaximized()
    })
    .then((unlisten) => {
      if (unmounted) unlisten()
      else unlistenResized = unlisten
    })
    .catch((err) => console.error('Failed to listen for window resize', err))
})

onBeforeUnmount(() => {
  unmounted = true
  unlistenResized?.()
  unlistenResized = null
})
</script>

<template>
  <header class="titlebar" data-tauri-drag-region="deep">
    <div class="titlebar-brand">
      <span class="titlebar-logo" aria-hidden="true">
        <svg
          viewBox="0 0 24 24"
          width="14"
          height="14"
          fill="none"
          stroke="currentColor"
          stroke-width="1.6"
          stroke-linecap="round"
          stroke-linejoin="round"
        >
          <rect x="3" y="4" width="18" height="16" rx="3" />
          <circle cx="8.5" cy="9.5" r="1.25" fill="currentColor" stroke="none" />
          <path d="m4 16.5 4.5-4.5 3.5 3.5 3-3L20 17" />
        </svg>
      </span>
      <span class="titlebar-title">Imagin</span>
    </div>

    <div class="titlebar-controls">
      <button
        type="button"
        class="titlebar-btn"
        :title="t('common.minimize')"
        :aria-label="t('common.minimize')"
        @click="onMinimize"
      >
        <Minus :size="16" />
      </button>
      <button
        type="button"
        class="titlebar-btn"
        :title="maximized ? t('common.restore') : t('common.maximize')"
        :aria-label="maximized ? t('common.restore') : t('common.maximize')"
        @click="onToggleMaximize"
      >
        <Copy v-if="maximized" :size="13" />
        <Square v-else :size="13" />
      </button>
      <button
        type="button"
        class="titlebar-btn close"
        :title="t('common.close')"
        :aria-label="t('common.close')"
        @click="onClose"
      >
        <X :size="16" />
      </button>
    </div>
  </header>
</template>
