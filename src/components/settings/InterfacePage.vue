<script setup lang="ts">
import {
  animationsEnabled,
  closeBehavior,
  disableBlur,
  nativeTitlebar,
  rememberWindowState,
  sidebarCollapsed,
} from '../../stores/preferences'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      title="界面"
      :keys="[
        'animationsEnabled',
        'disableBlur',
        'nativeTitlebar',
        'rememberWindowState',
        'closeBehavior',
        'sidebarCollapsed',
      ]"
    />

    <SettingCard title="界面行为">
      <SettingRow label="界面动画" setting-key="animationsEnabled">
        <el-switch v-model="animationsEnabled" aria-label="界面动画" />
      </SettingRow>
      <SettingRow
        label="关闭所有模糊"
        desc="关闭灯箱占位图与面板背景的模糊效果"
        setting-key="disableBlur"
      >
        <el-switch v-model="disableBlur" aria-label="关闭所有模糊" />
      </SettingRow>
      <SettingRow label="使用原生标题栏" desc="关闭时使用自绘标题栏" setting-key="nativeTitlebar">
        <el-switch v-model="nativeTitlebar" aria-label="使用原生标题栏" />
      </SettingRow>
      <SettingRow label="折叠侧栏" setting-key="sidebarCollapsed">
        <el-switch v-model="sidebarCollapsed" aria-label="折叠侧栏" />
      </SettingRow>
    </SettingCard>

    <SettingCard title="窗口与托盘">
      <SettingRow
        label="记住窗口状态"
        desc="退出时保存窗口大小、位置与最大化状态，下次启动时恢复"
        setting-key="rememberWindowState"
      >
        <el-switch v-model="rememberWindowState" aria-label="记住窗口状态" />
      </SettingRow>
      <SettingRow
        label="关闭主窗口时"
        desc="询问：每次关闭时确认；直接关闭：退出软件；最小化到托盘：隐藏窗口并继续在后台运行"
        setting-key="closeBehavior"
      >
        <el-radio-group v-model="closeBehavior" aria-label="关闭主窗口时">
          <el-radio-button value="ask">询问</el-radio-button>
          <el-radio-button value="close">直接关闭</el-radio-button>
          <el-radio-button value="minimizeToTray">最小化到托盘</el-radio-button>
        </el-radio-group>
      </SettingRow>
    </SettingCard>
  </div>
</template>
