<script setup lang="ts">
import { FolderCog } from 'lucide-vue-next'

import { t } from '../../i18n'
import { scanExcludeHidden } from '../../stores/preferences'
import { rootManagerOpen } from '../../stores/rootManager'
import {
  folderAutoCollapseCount,
  folderSectionMode,
  folderSectionVisible,
  rootSortMode,
} from '../../stores/rootPrefs'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      :title="t('settings.pages.folders')"
      :keys="[
        'folderSectionVisible',
        'scanExcludeHidden',
        'folderSectionMode',
        'folderAutoCollapseCount',
        'rootSortMode',
      ]"
    />

    <SettingCard :title="t('settings.folders.listCard')">
      <SettingRow
        :label="t('settings.folders.showFolders')"
        :desc="t('settings.folders.showFoldersDesc')"
        setting-key="folderSectionVisible"
      >
        <el-switch
          v-model="folderSectionVisible"
          :aria-label="t('settings.folders.showFolders')"
        />
      </SettingRow>
      <SettingRow :label="t('settings.folders.mode')" setting-key="folderSectionMode">
        <el-select
          v-model="folderSectionMode"
          class="root-setting-select"
          :aria-label="t('settings.folders.mode')"
        >
          <el-option value="list" :label="t('settings.folders.modeList')" />
          <el-option value="dropdown" :label="t('settings.folders.modeDropdown')" />
          <el-option value="auto" :label="t('settings.folders.modeAuto')" />
        </el-select>
      </SettingRow>
      <SettingRow
        :label="t('settings.folders.autoCollapse')"
        setting-key="folderAutoCollapseCount"
      >
        <el-input-number
          v-model="folderAutoCollapseCount"
          :min="1"
          :max="20"
          :step="1"
          :disabled="folderSectionMode !== 'auto'"
          controls-position="right"
          class="num-input"
          :aria-label="t('settings.folders.autoCollapse')"
        />
      </SettingRow>
      <SettingRow :label="t('settings.folders.sort')" setting-key="rootSortMode">
        <el-select
          v-model="rootSortMode"
          class="root-setting-select"
          :aria-label="t('settings.folders.sort')"
        >
          <el-option value="manual" :label="t('rootManager.sort.manual')" />
          <el-option value="name" :label="t('rootManager.sort.name')" />
          <el-option value="addedAt" :label="t('rootManager.sort.addedAt')" />
          <el-option value="imageCount" :label="t('rootManager.sort.imageCount')" />
          <el-option value="recent" :label="t('rootManager.sort.recent')" />
        </el-select>
      </SettingRow>
    </SettingCard>

    <SettingCard :title="t('settings.folders.scanCard')">
      <SettingRow
        :label="t('settings.folders.excludeHidden')"
        :desc="t('settings.folders.excludeHiddenDesc')"
        setting-key="scanExcludeHidden"
      >
        <el-switch
          v-model="scanExcludeHidden"
          :aria-label="t('settings.folders.excludeHidden')"
        />
      </SettingRow>
      <SettingRow :label="t('settings.folders.manageRow')">
        <el-button @click="rootManagerOpen = true">
          <FolderCog :size="14" />
          <span>{{ t('common.manageFolders') }}</span>
        </el-button>
      </SettingRow>
    </SettingCard>
  </div>
</template>
