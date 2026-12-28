<script setup lang="ts">
import { ref } from 'vue'

import { t } from '../i18n'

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
    :title="t('closeDialog.title')"
    width="440px"
    align-center
    append-to-body
    :close-on-click-modal="!props.busy"
    :close-on-press-escape="!props.busy"
    :show-close="!props.busy"
    @update:model-value="onVisible"
  >
    <p class="dialog-text">{{ t('closeDialog.message') }}</p>
    <el-checkbox v-model="remember" :disabled="props.busy">
      {{ t('closeDialog.remember') }}
    </el-checkbox>
    <template #footer>
      <el-button :disabled="props.busy" @click="emit('cancel')">{{ t('common.cancel') }}</el-button>
      <el-button :disabled="props.busy" @click="emit('close', remember)">
        {{ t('common.closeApp') }}
      </el-button>
      <el-button type="primary" :disabled="props.busy" @click="emit('minimize', remember)">
        {{ t('common.minimizeToTray') }}
      </el-button>
    </template>
  </el-dialog>
</template>
