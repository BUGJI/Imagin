<script setup lang="ts">
import { computed, nextTick, ref, watch, type Component } from 'vue'
import { Settings as SettingsIcon } from 'lucide-vue-next'

import type { RootInfo } from '../api/types'
import type { SettingsSection } from '../types/settings'
import AboutPage from './settings/AboutPage.vue'
import CachePage from './settings/CachePage.vue'
import CardPage from './settings/CardPage.vue'
import DevOptionsPage from './settings/DevOptionsPage.vue'
import FavoritesPage from './settings/FavoritesPage.vue'
import GridPage from './settings/GridPage.vue'
import InterfacePage from './settings/InterfacePage.vue'
import LightboxPage from './settings/LightboxPage.vue'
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
  grid: GridPage,
  card: CardPage,
  lightbox: LightboxPage,
  cache: CachePage,
  favorites: FavoritesPage,
  tags: TagsPage,
  'dev-options': DevOptionsPage,
  about: AboutPage,
}

const currentPage = computed(() => pageMap[active.value] ?? ThemePage)

const contentRef = ref<HTMLElement | null>(null)
watch(active, () => {
  void nextTick(() => {
    if (contentRef.value) contentRef.value.scrollTop = 0
  })
})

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
    width="min(1160px, calc(100vw - 48px))"
    top="24px"
    append-to-body
    class="settings-dialog"
    modal-class="settings-overlay"
    @update:model-value="onVisible"
  >
    <template #header>
      <div class="settings-header">
        <SettingsIcon :size="20" />
        <span>设置</span>
      </div>
    </template>

    <div class="settings-layout">
      <SettingsNav v-model="active" />
      <div ref="contentRef" class="settings-content">
        <Transition name="fade" mode="out-in">
          <component
            :is="currentPage"
            :key="active"
            @rebuild="onPageRebuild"
            @close="emit('close')"
          />
        </Transition>
      </div>
    </div>
  </el-dialog>
</template>
