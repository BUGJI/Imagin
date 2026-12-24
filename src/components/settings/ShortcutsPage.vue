<script setup lang="ts">
import { computed } from 'vue'

import { lightboxCopyAction } from '../../stores/preferences'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
import ShortcutKeys from './ShortcutKeys.vue'
import { SHORTCUT_GROUPS, SHORTCUTS, type ShortcutId, type ShortcutItem } from './shortcuts'

const LIGHTBOX_COPY_ID: ShortcutId = 'shortcut-lightbox-copy'

const copyLabel = computed(() =>
  lightboxCopyAction.value === 'content' ? '复制图片内容' : '复制原文件',
)

function resolveLabel(item: ShortcutItem): string {
  return item.id === LIGHTBOX_COPY_ID ? copyLabel.value : item.label
}

const groups = computed(() =>
  SHORTCUT_GROUPS.map((group) => ({
    ...group,
    items: SHORTCUTS.filter((item) => item.group === group.id),
  })),
)
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader title="快捷键" :keys="['lightboxCopyAction']" />

    <SettingCard
      title="复制行为"
      desc="决定在灯箱中按 Ctrl+C 时复制什么；Ctrl+Shift+C 始终复制完整路径"
    >
      <SettingRow
        label="灯箱 Ctrl+C"
        :desc="
          lightboxCopyAction === 'content'
            ? '复制解码后的图片像素内容（位图），可直接粘贴到聊天、文档等应用'
            : '复制原始图片文件，可在文件管理器或支持文件粘贴的应用中粘贴'
        "
        setting-key="lightboxCopyAction"
      >
        <el-radio-group v-model="lightboxCopyAction" aria-label="灯箱 Ctrl+C 复制行为">
          <el-radio-button value="file">复制原文件</el-radio-button>
          <el-radio-button value="content">复制图片内容</el-radio-button>
        </el-radio-group>
      </SettingRow>
    </SettingCard>

    <SettingCard v-for="group in groups" :key="group.id" :title="group.title">
      <SettingRow
        v-for="item in group.items"
        :key="item.id"
        :label="resolveLabel(item)"
        :desc="item.desc"
        :setting-key="item.id"
      >
        <ShortcutKeys :shortcuts="item.shortcuts" :separator="item.separator" />
      </SettingRow>
    </SettingCard>
  </div>
</template>
