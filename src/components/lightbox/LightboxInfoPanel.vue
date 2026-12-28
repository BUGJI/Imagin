<script setup lang="ts">
import type { ImageItem } from '../../api/types'
import type { TagReadState } from '../../composables/useLightboxTags'
import { t } from '../../i18n'
import { formatBytes, formatDate } from '../../utils/format'

defineProps<{
  item: ImageItem
  dimsText: string
  thumbStateText: string
  favorite: boolean
  favoritesEnabled: boolean
  tagsEnabled: boolean
  tagReadState: TagReadState
  tagNames: string[]
}>()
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
  </aside>
</template>
