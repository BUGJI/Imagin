<script setup lang="ts">
import { computed } from 'vue'

import type { ShortcutDisplay } from './shortcuts'

const props = withDefaults(
  defineProps<{
    shortcuts: readonly ShortcutDisplay[]
    separator?: 'or' | 'slash'
  }>(),
  { separator: 'or' },
)

/** 读屏时符号键的朗读名称 */
const SPOKEN_KEYS: Record<string, string> = {
  '+': '加号',
  '-': '减号',
  '=': '等号',
  '←': '左方向键',
  '↑': '上方向键',
  '↓': '下方向键',
  '→': '右方向键',
}

function spokenItem(item: ShortcutDisplay): string {
  if ('text' in item) return item.text
  const keys = item.keys.map((key) => SPOKEN_KEYS[key] ?? key)
  return keys.join(item.join === 'plus' ? ' 加 ' : '、')
}

const ariaLabel = computed(() => props.shortcuts.map(spokenItem).join(' 或 '))
const separatorText = computed(() => (props.separator === 'slash' ? '/' : '或'))
</script>

<template>
  <span class="shortcut-keys" role="img" :aria-label="ariaLabel">
    <template v-for="(item, index) in shortcuts" :key="index">
      <span
        v-if="index > 0"
        :class="separator === 'slash' ? 'shortcut-slash' : 'shortcut-or'"
        aria-hidden="true"
      >{{ separatorText }}</span>
      <span v-if="'text' in item" class="shortcut-text">{{ item.text }}</span>
      <template v-else>
        <template v-for="(key, keyIndex) in item.keys" :key="keyIndex">
          <span
            v-if="keyIndex > 0 && item.join === 'plus'"
            class="shortcut-plus"
            aria-hidden="true"
          >+</span>
          <kbd class="shortcut-key">{{ key }}</kbd>
        </template>
      </template>
    </template>
  </span>
</template>
