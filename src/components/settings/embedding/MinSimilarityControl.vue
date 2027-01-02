<script setup lang="ts">
import { computed, ref, watch } from 'vue'

import { t } from '../../../i18n'
import {
  minSimilarityPresetFor,
  minSimilarityPresetsFor,
  recommendedMinSimilarity,
  type MinSimilarityPresetId,
} from '../../../utils/minSimilarity'

const props = withDefaults(
  defineProps<{
    modelValue: number | null
    recommended?: number | null
    disabled?: boolean
  }>(),
  { recommended: null, disabled: false },
)

const emit = defineEmits<{
  (e: 'update:modelValue', value: number | null): void
}>()

const effectiveRecommended = computed(() => recommendedMinSimilarity(props.recommended ?? undefined))
const presets = computed(() => minSimilarityPresetsFor(effectiveRecommended.value))

// 选择「自定义」后即使数值恰好等于某个预设，也保留自定义输入框。
const customMode = ref(minSimilarityPresetFor(props.modelValue, effectiveRecommended.value) === 'custom')
const lastEmitted = ref<number | null | undefined>(undefined)

watch(
  () => props.modelValue,
  (value) => {
    if (value !== lastEmitted.value) {
      customMode.value = minSimilarityPresetFor(value, effectiveRecommended.value) === 'custom'
    }
    lastEmitted.value = undefined
  },
)

// 模型推荐值变化时，原本采用推荐值的阈值自动跟随；自定义值保持不变。
watch(effectiveRecommended, (next, previous) => {
  if (
    !customMode.value &&
    typeof props.modelValue === 'number' &&
    Math.abs(props.modelValue - previous) < 1e-6 &&
    Math.abs(props.modelValue - next) >= 1e-6
  ) {
    lastEmitted.value = next
    emit('update:modelValue', next)
  }
})

const preset = computed<MinSimilarityPresetId>(() =>
  customMode.value ? 'custom' : minSimilarityPresetFor(props.modelValue, effectiveRecommended.value),
)
const customValue = computed(() =>
  typeof props.modelValue === 'number' ? props.modelValue : effectiveRecommended.value,
)

function presetLabel(item: { labelKey: string; value: number }): string {
  return t(item.labelKey, { value: item.value.toFixed(2) })
}

function update(value: number | null): void {
  lastEmitted.value = value
  emit('update:modelValue', value)
}

function onPresetChange(value: string | number | boolean | undefined): void {
  if (typeof value !== 'string') return
  if (value === 'off') {
    customMode.value = false
    update(null)
    return
  }
  if (value === 'custom') {
    customMode.value = true
    if (typeof props.modelValue !== 'number') update(effectiveRecommended.value)
    return
  }
  const found = presets.value.find((item) => item.id === value)
  if (found) {
    customMode.value = false
    update(found.value)
  }
}

function onCustomInput(value: number | undefined): void {
  if (typeof value !== 'number' || !Number.isFinite(value)) return
  customMode.value = true
  update(Math.round(value * 100) / 100)
}
</script>

<template>
  <div class="min-similarity-control">
    <el-select
      :model-value="preset"
      :disabled="disabled"
      class="embedding-select-sm min-similarity-select"
      :aria-label="t('embedding.minSimilarity')"
      @update:model-value="onPresetChange"
    >
      <el-option :label="t('embedding.minSimilarityOff')" value="off" />
      <el-option
        v-for="item in presets"
        :key="item.id"
        :label="presetLabel(item)"
        :value="item.id"
      />
      <el-option :label="t('embedding.minSimilarityCustom')" value="custom" />
    </el-select>
    <el-input-number
      v-if="preset === 'custom'"
      :model-value="customValue"
      :min="-1"
      :max="1"
      :step="0.01"
      :precision="2"
      :disabled="disabled"
      controls-position="right"
      class="num-input min-similarity-input"
      :aria-label="t('embedding.minSimilarityCustom')"
      @update:model-value="onCustomInput"
    />
    <span v-if="props.recommended != null" class="min-similarity-recommended settings-desc">
      {{ t('embedding.thresholdRecommended', { value: effectiveRecommended.toFixed(2) }) }}
    </span>
  </div>
</template>

<style scoped>
.min-similarity-control {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.min-similarity-recommended {
  white-space: nowrap;
}
</style>
