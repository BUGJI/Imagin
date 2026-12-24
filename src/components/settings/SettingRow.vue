<script setup lang="ts">
defineProps<{
  label: string
  desc?: string
}>()
</script>

<template>
  <div class="settings-row">
    <div class="settings-row-main">
      <div class="settings-label">{{ label }}</div>
      <div v-if="desc || $slots.desc" class="settings-desc">
        <slot name="desc">{{ desc }}</slot>
      </div>
    </div>
    <slot />
  </div>
</template>
