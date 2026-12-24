<script setup lang="ts">
import { computed, watch } from 'vue'
import { ElMessageBox } from 'element-plus'
import { Trash2 } from 'lucide-vue-next'

import { clearAllFavorites, favorites } from '../../stores/favorites'
import { activeRoot, exitSpecialView, library, reloadCurrentView } from '../../stores/library'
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
      `清空「${activeRoot.value ? rootDisplayName(activeRoot.value) : ''}」的全部收藏？`,
      '清空收藏',
      {
        type: 'warning',
        confirmButtonText: '清空',
        cancelButtonText: '取消',
        confirmButtonClass: 'el-button--danger',
      },
    )
  } catch {
    return
  }
  const ok = await clearAllFavorites(rid)
  if (!ok) return
  toast.success('已清空收藏')
  if (library.view === 'favorites') await reloadCurrentView()
}
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader title="收藏" :keys="['favoritesEnabled']" />

    <SettingCard title="收藏">
      <SettingRow label="收藏功能">
        <el-switch v-model="favoritesEnabled" aria-label="收藏功能" />
      </SettingRow>
      <SettingRow label="当前文件夹收藏">
        <template #desc>
          {{ activeRoot ? `${rootDisplayName(activeRoot)} · ${favorites.items.length} 张收藏` : '未选择文件夹' }}
        </template>
        <el-button
          type="danger"
          plain
          size="small"
          :disabled="!activeRoot || favorites.items.length === 0"
          @click="onClearFavorites"
        >
          <Trash2 :size="14" />
          <span>清空收藏</span>
        </el-button>
      </SettingRow>
    </SettingCard>
  </div>
</template>
