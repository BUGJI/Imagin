<script setup lang="ts">
import { computed, watch } from 'vue'
import { ElMessageBox } from 'element-plus'
import { Trash2 } from 'lucide-vue-next'

import { t, tp } from '../../i18n'
import { clearFavoritesAndSync } from '../../stores/coordinator'
import { favorites } from '../../stores/favorites'
import { activeRoot, exitSpecialView, library } from '../../stores/library'
import { favoritesEnabled } from '../../stores/preferences'
import { rootDisplayName } from '../../stores/rootPrefs'
import { toast } from '../../stores/toast'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'

const rootId = computed(() => library.activeRootId)

watch(favoritesEnabled, (value) => {
  if (!value && library.view === 'favorites') void exitSpecialView()
})

async function onClearFavorites(): Promise<void> {
  const rid = rootId.value
  if (rid === null) return
  try {
    await ElMessageBox.confirm(
      t('settings.favoritesPage.clearConfirmMessage', {
        name: activeRoot.value ? rootDisplayName(activeRoot.value) : '',
      }),
      t('settings.favoritesPage.clearConfirmTitle'),
      {
        type: 'warning',
        confirmButtonText: t('settings.favoritesPage.clearConfirmOk'),
        cancelButtonText: t('common.cancel'),
        confirmButtonClass: 'el-button--danger',
      },
    )
  } catch {
    return
  }
  const ok = await clearFavoritesAndSync(rid)
  if (!ok) return
  toast.success(t('settings.favoritesPage.cleared'))
}
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader :title="t('settings.pages.favorites')" :keys="['favoritesEnabled']" />

    <SettingCard :title="t('settings.favoritesPage.cardTitle')">
      <SettingRow
        :label="t('settings.favoritesPage.enabled')"
        setting-key="favoritesEnabled"
      >
        <el-switch
          v-model="favoritesEnabled"
          :aria-label="t('settings.favoritesPage.enabled')"
        />
      </SettingRow>
      <SettingRow :label="t('settings.favoritesPage.current')">
        <template #desc>
          {{
            activeRoot
              ? tp('settings.favoritesPage.summary', favorites.items.length, {
                  name: rootDisplayName(activeRoot),
                })
              : t('settings.favoritesPage.noFolder')
          }}
        </template>
        <el-button
          type="danger"
          plain
          size="small"
          :disabled="!activeRoot || favorites.items.length === 0"
          @click="onClearFavorites"
        >
          <Trash2 :size="14" />
          <span>{{ t('settings.favoritesPage.clear') }}</span>
        </el-button>
      </SettingRow>
    </SettingCard>
  </div>
</template>
