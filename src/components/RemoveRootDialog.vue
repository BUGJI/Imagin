<script setup lang="ts">
import { ref } from 'vue'

import type { RootInfo } from '../api/types'
import { rootDisplayName } from '../stores/rootPrefs'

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
      移除「<strong>{{ rootDisplayName(props.root) }}</strong>」？
    </p>
    <p class="dialog-sub">不删除原图。</p>

    <el-checkbox v-model="deleteCache" :disabled="props.busy || !props.root.available">
      同时删除缓存目录 <code>.imagin_cache</code>
    </el-checkbox>
    <p v-if="!props.root.available" class="dialog-hint">
      当前无法访问该文件夹，移除时将跳过缓存目录清理。
    </p>
    <p v-else-if="deleteCache" class="dialog-hint">
      将删除 {{ props.root.path }}/.imagin_cache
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
