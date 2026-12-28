<script setup lang="ts">
import { ref } from 'vue'

import type { RootInfo } from '../api/types'
import { t } from '../i18n'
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
    :title="t('common.removeFolder')"
    width="500px"
    align-center
    append-to-body
    :close-on-click-modal="!props.busy"
    :close-on-press-escape="!props.busy"
    :show-close="!props.busy"
    @update:model-value="onVisible"
  >
    <i18n-t keypath="removeRoot.confirmMessage" tag="p" class="dialog-text">
      <template #name>
        <strong>{{ rootDisplayName(props.root) }}</strong>
      </template>
    </i18n-t>
    <p class="dialog-sub">{{ t('removeRoot.sub') }}</p>

    <el-checkbox v-model="deleteCache" :disabled="props.busy || !props.root.available">
      <i18n-t keypath="removeRoot.deleteCache" tag="span">
        <template #cache><code>.imagin_cache</code></template>
      </i18n-t>
    </el-checkbox>
    <p v-if="!props.root.available" class="dialog-hint">
      {{ t('removeRoot.unavailableHint') }}
    </p>
    <p v-else-if="deleteCache" class="dialog-hint">
      {{ t('removeRoot.deletePath', { path: props.root.path }) }}
    </p>

    <template #footer>
      <el-button :disabled="props.busy" @click="emit('close')">{{ t('common.cancel') }}</el-button>
      <el-button
        type="danger"
        :loading="props.busy"
        :disabled="props.busy"
        @click="emit('confirm', deleteCache)"
      >
        {{ props.busy ? t('removeRoot.removing') : t('common.removeFolder') }}
      </el-button>
    </template>
  </el-dialog>
</template>
