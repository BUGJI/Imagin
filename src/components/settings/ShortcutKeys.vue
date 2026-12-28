<script setup lang="ts">
import { computed } from 'vue'

import { t } from '../../i18n'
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
  '+': 'shortcuts.spoken.plus',
  '-': 'shortcuts.spoken.minus',
  '=': 'shortcuts.spoken.equals',
  '←': 'shortcuts.spoken.left',
  '↑': 'shortcuts.spoken.up',
  '↓': 'shortcuts.spoken.down',
  '→': 'shortcuts.spoken.right',
}

function spokenItem(item: ShortcutDisplay): string {
  if ('textKey' in item) return t(item.textKey)
  const keys = item.keys.map((key) => {
    const messageKey = SPOKEN_KEYS[key]
    return messageKey ? t(messageKey) : key
  })
  const joiner = item.join === 'plus' ? t('shortcuts.spoken.joinPlus') : t('shortcuts.spoken.joinPlain')
  return keys.join(joiner)
}

const ariaLabel = computed(() =>
  props.shortcuts.map(spokenItem).join(t('shortcuts.spoken.or')),
)
const separatorText = computed(() => (props.separator === 'slash' ? '/' : t('shortcuts.or')))
</script>

<template>
  <span class="shortcut-keys" role="img" :aria-label="ariaLabel">
    <template v-for="(item, index) in shortcuts" :key="index">
      <span
        v-if="index > 0"
        :class="separator === 'slash' ? 'shortcut-slash' : 'shortcut-or'"
        aria-hidden="true"
      >{{ separatorText }}</span>
      <span v-if="'textKey' in item" class="shortcut-text">{{ t(item.textKey) }}</span>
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
