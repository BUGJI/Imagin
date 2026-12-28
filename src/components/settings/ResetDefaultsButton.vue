<script setup lang="ts">
import { RotateCcw } from 'lucide-vue-next'

import { t } from '../../i18n'
import { resetSettings } from '../../stores/settings'
import type { SettingKey } from '../../types/settings'

const props = defineProps<{
  keys: readonly SettingKey[]
}>()
</script>

<template>
  <el-button
    text
    size="small"
    class="reset-defaults-btn"
    :aria-label="t('settings.resetAria')"
    @click="resetSettings(props.keys)"
  >
    <RotateCcw :size="13" />
    <span>{{ t('settings.resetLabel') }}</span>
  </el-button>
</template>
