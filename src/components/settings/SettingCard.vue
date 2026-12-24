<script setup lang="ts">
defineProps<{
  title?: string
  desc?: string
}>()
</script>

<template>
  <section class="settings-group">
    <div v-if="title" class="settings-section-title">{{ title }}</div>
    <p v-if="desc" class="settings-section-desc">{{ desc }}</p>
    <slot />
  </section>
</template>
