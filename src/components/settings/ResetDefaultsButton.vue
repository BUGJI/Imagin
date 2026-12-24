<script setup lang="ts">
import { RotateCcw } from 'lucide-vue-next'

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
    :aria-label="'恢复本页默认设置'"
    @click="resetSettings(props.keys)"
  >
    <RotateCcw :size="13" />
    <span>恢复默认</span>
  </el-button>
</template>
