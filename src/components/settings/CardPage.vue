<script setup lang="ts">
import {
  COLUMN_BASE_WIDTH,
  DEFAULT_ZOOM,
  ZOOM_MAX_MAX,
  ZOOM_MAX_MIN,
  ZOOM_MIN,
  cardExtMode,
  cardNameMode,
  favoriteButtonMode,
  itemZoom,
  rememberZoom,
  viewMode,
  wheelAction,
  zoomMax,
} from '../../stores/preferences'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      title="网格与卡片"
      desc="浏览模式、卡片缩放与卡片元素显示方式，修改后自动保存。"
      :keys="[
        'viewMode',
        'itemZoom',
        'zoomMax',
        'rememberZoom',
        'cardNameMode',
        'cardExtMode',
        'cardFavMode',
        'lightboxWheelAction',
      ]"
    />

    <SettingCard title="浏览与缩放">
      <SettingRow label="浏览模式" desc="瀑布流按原比例，网格为等大方块">
        <el-radio-group v-model="viewMode" aria-label="浏览模式">
          <el-radio-button value="masonry">瀑布流</el-radio-button>
          <el-radio-button value="grid">网格</el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow label="卡片缩放">
        <template #desc>
          {{ itemZoom.toFixed(1) }}× · 列宽约 {{ Math.round(COLUMN_BASE_WIDTH / itemZoom) }} px · 值越大卡片越小，一行容纳更多
        </template>
        <el-slider
          v-model="itemZoom"
          class="settings-slider"
          :min="ZOOM_MIN"
          :max="zoomMax"
          :step="0.1"
          :show-tooltip="false"
          aria-label="卡片缩放"
        />
      </SettingRow>
      <SettingRow
        label="缩放滑块最大值"
        :desc="`主界面缩放滑块的最大值（${ZOOM_MAX_MIN} ~ ${ZOOM_MAX_MAX}）`"
      >
        <el-input-number
          v-model="zoomMax"
          :min="ZOOM_MAX_MIN"
          :max="ZOOM_MAX_MAX"
          controls-position="right"
          class="num-input"
        />
      </SettingRow>
      <SettingRow
        label="记忆缩放"
        :desc="`记住主界面的缩放值，下次启动恢复；关闭时每次启动默认 ${DEFAULT_ZOOM.toFixed(1)}`"
      >
        <el-switch v-model="rememberZoom" aria-label="记忆缩放" />
      </SettingRow>
    </SettingCard>

    <SettingCard title="卡片显示">
      <SettingRow label="卡片文件名" desc="卡片底部显示文件名">
        <el-radio-group v-model="cardNameMode" size="small" aria-label="卡片文件名显示方式">
          <el-radio-button value="none">隐藏</el-radio-button>
          <el-radio-button value="hover">悬停</el-radio-button>
          <el-radio-button value="always">常显</el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow label="格式角标" desc="卡片右上角格式角标">
        <el-radio-group v-model="cardExtMode" size="small" aria-label="格式角标显示方式">
          <el-radio-button value="none">隐藏</el-radio-button>
          <el-radio-button value="hover">悬停</el-radio-button>
          <el-radio-button value="always">常显</el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow label="收藏按钮" desc="卡片左上角收藏按钮">
        <el-radio-group v-model="favoriteButtonMode" size="small" aria-label="收藏按钮显示方式">
          <el-radio-button value="none">隐藏</el-radio-button>
          <el-radio-button value="hover">悬停</el-radio-button>
          <el-radio-button value="always">常显</el-radio-button>
        </el-radio-group>
      </SettingRow>
    </SettingCard>

    <SettingCard title="灯箱">
      <SettingRow label="滚轮行为">
        <template #desc>
          {{ wheelAction === 'navigate' ? '滚轮切换上一张 / 下一张' : '滚轮缩放 · 放大后拖拽平移 · 双击复位' }}
        </template>
        <el-radio-group v-model="wheelAction" size="small" aria-label="灯箱滚轮行为">
          <el-radio-button value="zoom">缩放图片</el-radio-button>
          <el-radio-button value="navigate">切换图片</el-radio-button>
        </el-radio-group>
      </SettingRow>
    </SettingCard>
  </div>
</template>
