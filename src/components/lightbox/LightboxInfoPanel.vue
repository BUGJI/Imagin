<script setup lang="ts">
import type { ImageItem } from '../../api/types'
import type { TagReadState } from '../../composables/useLightboxTags'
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
    <h3>图片信息</h3>
    <dl>
      <dt>文件名</dt>
      <dd :title="item.name">{{ item.name }}</dd>
      <dt>相对路径</dt>
      <dd :title="item.rel">{{ item.rel }}</dd>
      <dt>尺寸</dt>
      <dd>{{ dimsText }}</dd>
      <dt>格式</dt>
      <dd>{{ item.ext.toUpperCase() }}</dd>
      <dt>大小</dt>
      <dd>{{ formatBytes(item.size) }}</dd>
      <dt>修改时间</dt>
      <dd>{{ formatDate(item.mtime) }}</dd>
      <dt>缩略图</dt>
      <dd>{{ thumbStateText }}</dd>
      <template v-if="favoritesEnabled">
        <dt>收藏</dt>
        <dd>{{ favorite ? '已收藏' : '未收藏' }}</dd>
      </template>
      <template v-if="tagsEnabled">
        <dt>标签</dt>
        <dd v-if="tagReadState === 'loading'">正在读取…</dd>
        <dd v-else-if="tagReadState === 'error'">读取失败</dd>
        <dd v-else>{{ tagNames.length ? tagNames.join('、') : '无' }}</dd>
      </template>
    </dl>
  </aside>
</template>
