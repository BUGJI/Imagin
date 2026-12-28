<script setup lang="ts">
import { computed } from 'vue'

import { t } from '../../i18n'
import { lightboxCopyAction } from '../../stores/preferences'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
import ShortcutKeys from './ShortcutKeys.vue'
import {
  SHORTCUT_GROUPS,
  SHORTCUTS,
  shortcutDesc,
  shortcutLabel,
  type ShortcutId,
  type ShortcutItem,
} from './shortcuts'

const LIGHTBOX_COPY_ID: ShortcutId = 'shortcut-lightbox-copy'

const copyLabel = computed(() =>
  lightboxCopyAction.value === 'content' ? t('common.copyContent') : t('common.copyFile'),
)

function resolveLabel(item: ShortcutItem): string {
  return item.id === LIGHTBOX_COPY_ID ? copyLabel.value : shortcutLabel(item)
}

const groups = computed(() =>
  SHORTCUT_GROUPS.map((group) => ({
    ...group,
    title: t(`shortcuts.groups.${group.id}`),
    items: SHORTCUTS.filter((item) => item.group === group.id),
  })),
)
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      :title="t('settings.pages.shortcuts')"
      :keys="['lightboxCopyAction']"
    />

    <SettingCard
      :title="t('settings.shortcutsPage.copyCard')"
      :desc="t('settings.shortcutsPage.copyCardDesc')"
    >
      <SettingRow
        :label="t('settings.shortcutsPage.copyRow')"
        :desc="
          lightboxCopyAction === 'content'
            ? t('settings.shortcutsPage.copyContentDesc')
            : t('settings.shortcutsPage.copyFileDesc')
        "
        setting-key="lightboxCopyAction"
      >
        <el-radio-group v-model="lightboxCopyAction" :aria-label="t('settings.shortcutsPage.copyAria')">
          <el-radio-button value="file">{{ t('common.copyFile') }}</el-radio-button>
          <el-radio-button value="content">{{ t('common.copyContent') }}</el-radio-button>
        </el-radio-group>
      </SettingRow>
    </SettingCard>

    <SettingCard v-for="group in groups" :key="group.id" :title="group.title">
      <SettingRow
        v-for="item in group.items"
        :key="item.id"
        :label="resolveLabel(item)"
        :desc="shortcutDesc(item)"
        :setting-key="item.id"
      >
        <ShortcutKeys :shortcuts="item.shortcuts" :separator="item.separator" />
      </SettingRow>
    </SettingCard>
  </div>
</template>
