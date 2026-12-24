<script setup lang="ts">
import { FolderCog } from 'lucide-vue-next'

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
      title="文件夹与侧栏"
      :keys="[
        'folderSectionVisible',
        'scanExcludeHidden',
        'folderSectionMode',
        'folderAutoCollapseCount',
        'rootSortMode',
      ]"
    />

    <SettingCard title="文件夹列表">
      <SettingRow label="显示文件夹" desc="关闭后隐藏侧栏的文件夹列表" setting-key="folderSectionVisible">
        <el-switch v-model="folderSectionVisible" aria-label="显示文件夹" />
      </SettingRow>
      <SettingRow
        label="排除隐藏文件夹"
        desc="扫描时跳过以 . 开头或带隐藏属性的文件夹"
        setting-key="scanExcludeHidden"
      >
        <el-switch v-model="scanExcludeHidden" aria-label="排除隐藏文件夹" />
      </SettingRow>
      <SettingRow label="文件夹显示方式" setting-key="folderSectionMode">
        <el-select
          v-model="folderSectionMode"
          class="root-setting-select"
          aria-label="文件夹显示方式"
        >
          <el-option value="list" label="全部列出" />
          <el-option value="dropdown" label="仅当前文件夹（下拉）" />
          <el-option value="auto" label="自动（超过阈值时下拉）" />
        </el-select>
      </SettingRow>
      <SettingRow label="自动收起阈值" setting-key="folderAutoCollapseCount">
        <el-input-number
          v-model="folderAutoCollapseCount"
          :min="1"
          :max="20"
          :step="1"
          :disabled="folderSectionMode !== 'auto'"
          controls-position="right"
          class="num-input"
          aria-label="自动收起阈值"
        />
      </SettingRow>
      <SettingRow label="文件夹排序" setting-key="rootSortMode">
        <el-select
          v-model="rootSortMode"
          class="root-setting-select"
          aria-label="文件夹排序"
        >
          <el-option value="manual" label="手动排序" />
          <el-option value="name" label="按名称" />
          <el-option value="addedAt" label="按添加时间" />
          <el-option value="imageCount" label="按图片数量" />
          <el-option value="recent" label="按最近访问" />
        </el-select>
      </SettingRow>
      <SettingRow label="管理文件夹">
        <el-button @click="rootManagerOpen = true">
          <FolderCog :size="14" />
          <span>管理文件夹</span>
        </el-button>
      </SettingRow>
    </SettingCard>
  </div>
</template>
