<script setup lang="ts">
const model = defineModel<number>({ required: true })

withDefaults(
  defineProps<{
    min: number
    max: number
    step?: number
    precision?: number
    suffix?: string
    disabled?: boolean
    ariaLabel?: string
  }>(),
  {
    step: 1,
    precision: 0,
    suffix: '',
    disabled: false,
  },
)
</script>

<template>
  <div class="setting-slider">
    <el-slider
      v-model="model"
      :min="min"
      :max="max"
      :step="step"
      :show-tooltip="false"
      :disabled="disabled"
      :aria-label="ariaLabel"
    />
    <el-input-number
      v-model="model"
      :min="min"
      :max="max"
      :step="step"
      :precision="precision"
      :controls="false"
      :disabled="disabled"
      :aria-label="ariaLabel"
      class="setting-slider-input"
    />
    <span v-if="suffix" class="setting-slider-suffix">{{ suffix }}</span>
  </div>
</template>
