<script setup lang="ts">
import { t } from '../../i18n'
import {
  cardExtMode,
  cardMatchMode,
  cardNameMode,
  cardScoreMode,
  favoriteButtonMode,
} from '../../stores/preferences'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      :title="t('settings.pages.card')"
      :keys="['cardNameMode', 'cardExtMode', 'cardFavMode', 'cardMatchMode', 'cardScoreMode']"
    />

    <SettingCard :title="t('settings.card.displayCard')">
      <SettingRow :label="t('settings.card.fileName')" setting-key="cardNameMode">
        <el-radio-group v-model="cardNameMode" :aria-label="t('settings.card.fileNameAria')">
          <el-radio-button value="none">{{ t('settings.card.none') }}</el-radio-button>
          <el-radio-button value="hover">{{ t('settings.card.hover') }}</el-radio-button>
          <el-radio-button value="always">{{ t('settings.card.always') }}</el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow :label="t('settings.card.ext')" setting-key="cardExtMode">
        <el-radio-group v-model="cardExtMode" :aria-label="t('settings.card.extAria')">
          <el-radio-button value="none">{{ t('settings.card.none') }}</el-radio-button>
          <el-radio-button value="hover">{{ t('settings.card.hover') }}</el-radio-button>
          <el-radio-button value="always">{{ t('settings.card.always') }}</el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow :label="t('settings.card.fav')" setting-key="cardFavMode">
        <el-radio-group v-model="favoriteButtonMode" :aria-label="t('settings.card.favAria')">
          <el-radio-button value="none">{{ t('settings.card.none') }}</el-radio-button>
          <el-radio-button value="hover">{{ t('settings.card.hover') }}</el-radio-button>
          <el-radio-button value="always">{{ t('settings.card.always') }}</el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow :label="t('settings.card.match')" setting-key="cardMatchMode">
        <el-radio-group v-model="cardMatchMode" :aria-label="t('settings.card.matchAria')">
          <el-radio-button value="none">{{ t('settings.card.none') }}</el-radio-button>
          <el-radio-button value="hover">{{ t('settings.card.hover') }}</el-radio-button>
          <el-radio-button value="always">{{ t('settings.card.always') }}</el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow :label="t('settings.card.score')" setting-key="cardScoreMode">
        <el-radio-group v-model="cardScoreMode" :aria-label="t('settings.card.scoreAria')">
          <el-radio-button value="none">{{ t('settings.card.none') }}</el-radio-button>
          <el-radio-button value="hover">{{ t('settings.card.hover') }}</el-radio-button>
          <el-radio-button value="always">{{ t('settings.card.always') }}</el-radio-button>
        </el-radio-group>
      </SettingRow>
    </SettingCard>
  </div>
</template>
