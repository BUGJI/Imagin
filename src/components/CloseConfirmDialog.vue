<script setup lang="ts">
import { ref } from 'vue'

const props = withDefaults(
  defineProps<{
    busy?: boolean
  }>(),
  {
    busy: false,
  },
)

const emit = defineEmits<{
  (e: 'minimize', remember: boolean): void
  (e: 'close', remember: boolean): void
  (e: 'cancel'): void
}>()

const remember = ref(false)

function onVisible(visible: boolean): void {
  if (!visible && !props.busy) emit('cancel')
}
</script>

<template>
  <el-dialog
    :model-value="true"
    title="关闭 Imagin"
    width="440px"
    align-center
    append-to-body
    :close-on-click-modal="!props.busy"
    :close-on-press-escape="!props.busy"
    :show-close="!props.busy"
    @update:model-value="onVisible"
  >
    <p class="dialog-text">关闭主窗口后要怎么做？</p>
    <el-checkbox v-model="remember" :disabled="props.busy">
      记住我的选择，不再询问
    </el-checkbox>
    <template #footer>
      <el-button :disabled="props.busy" @click="emit('cancel')">取消</el-button>
      <el-button :disabled="props.busy" @click="emit('close', remember)">退出软件</el-button>
      <el-button type="primary" :disabled="props.busy" @click="emit('minimize', remember)">
        最小化到托盘
      </el-button>
    </template>
  </el-dialog>
</template>
