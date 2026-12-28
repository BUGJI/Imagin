<script setup lang="ts">
import { t } from '../i18n'

const props = withDefaults(
  defineProps<{
    title: string
    message: string
    confirmText?: string
    cancelText?: string
    danger?: boolean
    busy?: boolean
  }>(),
  {
    danger: false,
    busy: false,
  },
)

const emit = defineEmits<{ (e: 'confirm'): void; (e: 'cancel'): void }>()

function onVisible(visible: boolean): void {
  if (!visible) emit('cancel')
}
</script>

<template>
  <el-dialog
    :model-value="true"
    :title="props.title"
    width="430px"
    align-center
    append-to-body
    :close-on-click-modal="!props.busy"
    :close-on-press-escape="!props.busy"
    :show-close="!props.busy"
    @update:model-value="onVisible"
  >
    <p class="dialog-text">{{ props.message }}</p>
    <template #footer>
      <el-button :disabled="props.busy" @click="emit('cancel')">
        {{ props.cancelText ?? t('common.cancel') }}
      </el-button>
      <el-button
        :type="props.danger ? 'danger' : 'primary'"
        :loading="props.busy"
        @click="emit('confirm')"
      >
        {{ props.busy ? t('common.processing') : (props.confirmText ?? t('common.confirm')) }}
      </el-button>
    </template>
  </el-dialog>
</template>
