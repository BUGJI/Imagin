<script setup lang="ts">
import { ref, watch } from 'vue'

import { ocrDocument } from '../../api/backend'
import type { ImageItem, OcrDocument } from '../../api/types'
import type { TagReadState } from '../../composables/useLightboxTags'
import { t } from '../../i18n'
import { ocrEnabled } from '../../stores/ocr'
import { toast } from '../../stores/toast'
import { formatBytes, formatDate } from '../../utils/format'

const props = defineProps<{
  item: ImageItem
  dimsText: string
  thumbStateText: string
  favorite: boolean
  favoritesEnabled: boolean
  tagsEnabled: boolean
  tagReadState: TagReadState
  tagNames: string[]
}>()

const doc = ref<OcrDocument | null>(null)
watch([ocrEnabled, () => props.item], async ([enabled, item], _, onCleanup) => {
  let active = true
  onCleanup(() => { active = false })
  doc.value = null
  if (!enabled) return
  const result = await ocrDocument(item).catch(() => null)
  if (active) doc.value = result
}, { immediate: true })

async function copyText(): Promise<void> {
  if (!doc.value) return
  try {
    await navigator.clipboard.writeText(doc.value.text)
    toast.success(t('ocr.copied'))
  } catch (err) {
    toast.error(err)
  }
}
</script>

<template>
  <aside class="lb-info" @click.stop @wheel.stop>
    <h3>{{ t('lightboxInfo.title') }}</h3>
    <dl>
      <dt>{{ t('lightboxInfo.fileName') }}</dt>
      <dd :title="item.name">{{ item.name }}</dd>
      <dt>{{ t('lightboxInfo.relativePath') }}</dt>
      <dd :title="item.rel">{{ item.rel }}</dd>
      <dt>{{ t('lightboxInfo.dimensions') }}</dt>
      <dd>{{ dimsText }}</dd>
      <dt>{{ t('lightboxInfo.format') }}</dt>
      <dd>{{ item.ext.toUpperCase() }}</dd>
      <dt>{{ t('lightboxInfo.size') }}</dt>
      <dd>{{ formatBytes(item.size) }}</dd>
      <dt>{{ t('lightboxInfo.modified') }}</dt>
      <dd>{{ formatDate(item.mtime) }}</dd>
      <dt>{{ t('lightboxInfo.thumbnail') }}</dt>
      <dd>{{ thumbStateText }}</dd>
      <template v-if="favoritesEnabled">
        <dt>{{ t('lightboxInfo.favorite') }}</dt>
        <dd>
          {{ favorite ? t('lightboxInfo.favorited') : t('lightboxInfo.notFavorited') }}
        </dd>
      </template>
      <template v-if="tagsEnabled">
        <dt>{{ t('lightboxInfo.tags') }}</dt>
        <dd v-if="tagReadState === 'loading'">{{ t('lightboxInfo.tagLoading') }}</dd>
        <dd v-else-if="tagReadState === 'error'">{{ t('lightboxInfo.tagError') }}</dd>
        <dd v-else>
          {{ tagNames.length ? tagNames.join(t('lightboxInfo.tagSeparator')) : t('lightboxInfo.none') }}
        </dd>
      </template>
    </dl>
    <section v-if="ocrEnabled && doc" class="lb-ocr">
      <h3>{{ t('ocr.recognizedText') }}</h3>
      <small>{{ doc.profile.split('/')[0] }} · {{ formatDate(doc.recognizedAt) }}</small>
      <p>{{ doc.text }}</p>
      <el-button size="small" @click="copyText">{{ t('ocr.copy') }}</el-button>
    </section>
  </aside>
</template>

<style scoped>
.lb-ocr {
  margin-top: var(--s5);
  overflow-wrap: anywhere;
}

.lb-ocr p {
  white-space: pre-wrap;
  user-select: text;
  line-height: 1.6;
}
</style>
