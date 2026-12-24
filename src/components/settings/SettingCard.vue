<script setup lang="ts">
defineProps<{
  title?: string
}>()
</script>

<template>
  <section class="settings-group">
    <div v-if="title" class="settings-section-title">{{ title }}</div>
    <slot />
  </section>
</template>
