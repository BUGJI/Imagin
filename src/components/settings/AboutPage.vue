<script setup lang="ts">
import { appVersion } from '../../stores/library'
</script>

<template>
  <div class="settings-section about-section">
    <div class="settings-group about-group">
      <div class="about-card">
        <div class="about-logo" aria-hidden="true">
          <svg
            viewBox="0 0 24 24"
            width="24"
            height="24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <rect x="3" y="4" width="18" height="16" rx="3" />
            <circle cx="8.5" cy="9.5" r="1.25" fill="currentColor" stroke="none" />
            <path d="m4 16.5 4.5-4.5 3.5 3.5 3-3L20 17" />
          </svg>
        </div>
        <div>
          <div class="about-name">Imagin</div>
          <div class="about-version">版本 v{{ appVersion || '0.1.0' }}</div>
        </div>
      </div>
      <p class="about-desc">本地图片浏览器</p>
      <div class="about-tags">
        <el-tag effect="plain">Tauri 2</el-tag>
        <el-tag effect="plain">Rust</el-tag>
        <el-tag effect="plain">Vue 3</el-tag>
        <el-tag effect="plain">TypeScript</el-tag>
        <el-tag effect="plain">Element Plus</el-tag>
        <el-tag effect="plain">SQLite</el-tag>
      </div>
    </div>
  </div>
</template>
