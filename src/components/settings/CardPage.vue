<script setup lang="ts">
import {
  cardExtMode,
  cardNameMode,
  favoriteButtonMode,
} from '../../stores/preferences'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      title="卡片"
      :keys="['cardNameMode', 'cardExtMode', 'cardFavMode']"
    />

    <SettingCard title="卡片显示">
      <SettingRow label="卡片文件名" setting-key="cardNameMode">
        <el-radio-group v-model="cardNameMode" aria-label="卡片文件名显示方式">
          <el-radio-button value="none">隐藏</el-radio-button>
          <el-radio-button value="hover">悬停</el-radio-button>
          <el-radio-button value="always">常显</el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow label="格式角标" setting-key="cardExtMode">
        <el-radio-group v-model="cardExtMode" aria-label="格式角标显示方式">
          <el-radio-button value="none">隐藏</el-radio-button>
          <el-radio-button value="hover">悬停</el-radio-button>
          <el-radio-button value="always">常显</el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow label="收藏按钮" setting-key="cardFavMode">
        <el-radio-group v-model="favoriteButtonMode" aria-label="收藏按钮显示方式">
          <el-radio-button value="none">隐藏</el-radio-button>
          <el-radio-button value="hover">悬停</el-radio-button>
          <el-radio-button value="always">常显</el-radio-button>
        </el-radio-group>
      </SettingRow>
    </SettingCard>
  </div>
</template>
