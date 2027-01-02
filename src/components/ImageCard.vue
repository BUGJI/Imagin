<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ImageOff, Star } from 'lucide-vue-next'

import type { ImageItem } from '../api/types'
import { t } from '../i18n'
import { toggleFavoriteAndSync } from '../stores/coordinator'
import { isFavorite } from '../stores/favorites'
import { copyImageFile, copyImagePath } from '../stores/imageActions'
import { blockingJob, job } from '../stores/job'
import { ocrEnabled } from '../stores/ocr'
import { effectiveFavoriteButtonMode } from '../stores/preferences'
import { origImageVersion } from '../utils/imageKey'
import { imageUrl } from '../utils/url'

const props = withDefaults(
  defineProps<{
    item: ImageItem
    rootId: number
    index: number
    eager: boolean
    /** 严格位于视口内的卡片优先请求，缓冲区卡片让出连接给视口内容 */
    priority?: 'high' | 'low'
    tabbable?: boolean
  }>(),
  { priority: 'low', tabbable: true },
)
const emit = defineEmits<{
  (e: 'open', index: number): void
  (e: 'context', event: MouseEvent, index: number): void
  (e: 'move', key: string, index: number): void
}>()

type Mode = 'thumb' | 'orig' | 'failed'

// 有缓存时用缩略图；没有缓存（或尚未生成）时直接降级预览原图
const mode = ref<Mode>(props.item.hasThumb ? 'thumb' : 'orig')
const loaded = ref(false)
// 进入视口（或停止滚动后的缓冲区）才开始请求图片，滚动中缓冲卡片不抢解码资源
const started = ref(props.eager)
// 阻塞型任务弹窗未最小化时临时关闭预览，避免原图/缩略图解码与任务争抢资源；
// 最小化后或 OCR / 向量任务进行期间不影响前台预览
const previewSuppressed = computed(() => blockingJob.value !== null && !job.minimized)

watch(
  () => props.eager,
  (value) => {
    if (value) started.value = true
  },
)

watch(previewSuppressed, (suppressed) => {
  if (suppressed) loaded.value = false
})

const src = computed(() => {
  if (mode.value === 'failed') return ''
  // 缩略图使用重建版本号；原图使用 mtime(含毫秒内余数) + size，内容变化后切换 URL
  const version =
    mode.value === 'thumb' ? props.item.thumbVersion : origImageVersion(props.item)
  return imageUrl(props.rootId, props.item.rel, mode.value, version)
})
const usingOrig = computed(() => mode.value === 'orig')

function onLoad(): void {
  loaded.value = true
}

function onError(): void {
  if (mode.value === 'thumb') {
    // 缩略图 404（例如缓存文件被手动删除）：降级请求原图
    mode.value = 'orig'
    loaded.value = false
  } else {
    mode.value = 'failed'
  }
}

const fav = computed(() => isFavorite(props.rootId, props.item.rel))
const showFavorite = computed(() => effectiveFavoriteButtonMode.value !== 'none')

function onCardClick(event: MouseEvent): void {
  const target = event.target as HTMLElement | null
  if (target?.closest('.card-fav')) return
  emit('open', props.index)
}

function onCardKeydown(event: KeyboardEvent): void {
  if (event.target !== event.currentTarget) return
  if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === 'c') {
    event.preventDefault()
    if (event.shiftKey) void copyImagePath(props.rootId, props.item.rel)
    else void copyImageFile(props.rootId, props.item.rel)
    return
  }
  switch (event.key) {
    case 'Enter':
    case ' ':
      event.preventDefault()
      emit('open', props.index)
      break
    case 's':
    case 'S':
      if (!showFavorite.value) return
      event.preventDefault()
      void onToggleFav()
      break
    case 'ArrowLeft':
    case 'ArrowRight':
    case 'ArrowUp':
    case 'ArrowDown':
    case 'Home':
    case 'End':
    case 'PageUp':
    case 'PageDown':
      event.preventDefault()
      emit('move', event.key, props.index)
      break
    default:
      break
  }
}

function onContextMenu(event: MouseEvent): void {
  emit('context', event, props.index)
}

async function onToggleFav(): Promise<void> {
  await toggleFavoriteAndSync(props.rootId, props.item.rel)
}
</script>

<template>
  <div
    class="image-card"
    :class="{ loaded, failed: mode === 'failed', started, 'preview-off': previewSuppressed }"
    role="button"
    :tabindex="tabbable ? 0 : -1"
    :data-index="index"
    :aria-label="item.name"
    :aria-keyshortcuts="showFavorite ? 'S' : undefined"
    @click="onCardClick"
    @keydown="onCardKeydown"
    @contextmenu.prevent="onContextMenu"
  >
    <button
      v-if="showFavorite"
      type="button"
      class="card-fav"
      tabindex="-1"
      :class="{ 'is-fav': fav }"
      :aria-label="fav ? t('common.favoriteRemove') : t('common.favoriteAdd')"
      :aria-pressed="fav"
      @click.stop="onToggleFav"
    >
      <Star :size="14" :fill="fav ? 'currentColor' : 'none'" />
    </button>

    <template v-if="started && !previewSuppressed">
      <img
        v-if="mode !== 'failed'"
        :key="src"
        class="card-img"
        :src="src"
        :alt="item.name"
        :fetchpriority="priority"
        decoding="async"
        draggable="false"
        @load="onLoad"
        @error="onError"
      />
      <div v-else class="card-failed">
        <ImageOff :size="26" />
        <span>{{ t('imageCard.cannotPreview') }}</span>
      </div>
    </template>

    <div v-if="usingOrig && loaded" class="card-badge orig">{{ t('imageCard.original') }}</div>
    <div
      v-if="item.score != null"
      class="card-badge semantic-score"
      :title="t('embedding.similarityTitle')"
    >
      {{ item.score.toFixed(2) }}
    </div>
    <div class="card-badge right card-ext">{{ item.ext.toUpperCase() }}</div>
    <div v-if="ocrEnabled && item.matched" class="ocr-hit" :title="item.snippet || item.name">
      <span>{{ t(`ocr.match.${item.matched}`) }}</span>
      <div class="ocr-file">{{ item.name }}</div>
      <div v-if="item.snippet">{{ item.snippet }}</div>
    </div>
    <div v-else class="card-name">{{ item.name }}</div>
  </div>
</template>
