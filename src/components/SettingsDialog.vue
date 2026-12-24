<script setup lang="ts">
import { computed, ref, watch, type Component } from 'vue'
import { Settings as SettingsIcon } from 'lucide-vue-next'

import type { RootInfo } from '../api/types'
import type { SettingsSection } from '../types/settings'
import AboutPage from './settings/AboutPage.vue'
import CachePage from './settings/CachePage.vue'
import CardPage from './settings/CardPage.vue'
import DevOptionsPage from './settings/DevOptionsPage.vue'
import InterfacePage from './settings/InterfacePage.vue'
import SettingsNav from './settings/SettingsNav.vue'
import TagsPage from './settings/TagsPage.vue'
import ThemePage from './settings/ThemePage.vue'

const props = withDefaults(defineProps<{ section?: SettingsSection }>(), {
  section: 'theme',
})
const emit = defineEmits<{
  (e: 'close'): void
  (e: 'rebuild', root: RootInfo): void
}>()

const active = ref<SettingsSection>(props.section)
watch(
  () => props.section,
  (value) => {
    active.value = value
  },
)

const pageMap: Record<SettingsSection, Component> = {
  theme: ThemePage,
  interface: InterfacePage,
  card: CardPage,
  cache: CachePage,
  tags: TagsPage,
  'dev-options': DevOptionsPage,
  about: AboutPage,
}

const currentPage = computed(() => pageMap[active.value] ?? ThemePage)

function onVisible(visible: boolean): void {
  if (!visible) emit('close')
}

function onPageRebuild(root: RootInfo): void {
  emit('rebuild', root)
}
</script>

<template>
  <el-dialog
    :model-value="true"
    width="min(860px, calc(100vw - 32px))"
    top="7vh"
    append-to-body
    class="settings-dialog"
    @update:model-value="onVisible"
  >
    <template #header>
      <div class="settings-header">
        <SettingsIcon :size="18" />
        <span>设置</span>
      </div>
    </template>

    <div class="settings-layout">
      <SettingsNav v-model="active" />
      <div class="settings-content">
        <component :is="currentPage" @rebuild="onPageRebuild" @close="emit('close')" />
      </div>
    </div>

    <template #footer>
      <el-button @click="emit('close')">完成</el-button>
    </template>
  </el-dialog>
</template>
