<script setup lang="ts">
import { ref } from 'vue'

import type { RootInfo } from '../api/types'

const props = defineProps<{ root: RootInfo; busy: boolean }>()
const emit = defineEmits<{
  (e: 'close'): void
  (e: 'confirm', deleteCache: boolean): void
}>()

const deleteCache = ref(false)

function onVisible(visible: boolean): void {
  if (!visible && !props.busy) emit('close')
}
</script>

<template>
  <el-dialog
    :model-value="true"
    title="移除文件夹"
    width="500px"
    align-center
    append-to-body
    :close-on-click-modal="!props.busy"
    :close-on-press-escape="!props.busy"
    :show-close="!props.busy"
    @update:model-value="onVisible"
  >
    <p class="dialog-text">
      移除「<strong>{{ props.root.name }}</strong>」？
    </p>
    <p class="dialog-sub">仅从列表移除，不删除原始图片。</p>

    <el-checkbox v-model="deleteCache" :disabled="props.busy">
      同时删除缓存目录 <code>.imagin_cache</code>
    </el-checkbox>
    <p v-if="deleteCache" class="dialog-hint">
      将删除 {{ props.root.path }}/.imagin_cache（全部 WebP 缩略图与索引）。重新添加后需重建缓存。
    </p>

    <template #footer>
      <el-button :disabled="props.busy" @click="emit('close')">取消</el-button>
      <el-button
        type="danger"
        :loading="props.busy"
        :disabled="props.busy"
        @click="emit('confirm', deleteCache)"
      >
        {{ props.busy ? '移除中' : '移除文件夹' }}
      </el-button>
    </template>
  </el-dialog>
</template>
