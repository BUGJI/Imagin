<script setup lang="ts">
import { computed, ref, watch } from 'vue'

import type { CacheJobMode, RootInfo } from '../../api/types'
import { enqueue, job, MODE_LABELS } from '../../stores/job'
import { activeRoot, library } from '../../stores/library'
import { flushSetting, useSetting } from '../../stores/settings'
import { toast } from '../../stores/toast'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'

const emit = defineEmits<{
  (e: 'rebuild', root: RootInfo): void
}>()

const saved = ref(false)
const saving = ref(false)

function markSaved(): void {
  saved.value = true
}

const thumbWidth = useSetting('thumbWidth', { debounce: 500, onSaved: markSaved })
const thumbQuality = useSetting('thumbQuality', { debounce: 500, onSaved: markSaved })
const workers = useSetting('workers', { debounce: 500, onSaved: markSaved })

watch([thumbWidth, thumbQuality, workers], () => {
  saved.value = false
})

/** 立即保存三项缓存设置（跳过防抖） */
async function saveCacheNow(): Promise<void> {
  saving.value = true
  try {
    const results = await Promise.all([
      flushSetting('thumbWidth'),
      flushSetting('thumbQuality'),
      flushSetting('workers'),
    ])
    if (results.every(Boolean)) {
      saved.value = true
      toast.success('缓存设置已保存 · 重建后生效')
    }
  } finally {
    saving.value = false
  }
}

// ---------- 维护工具（更新索引 / 重建缓存 / 扫描缓存 / 清理缓存） ----------

const maintainRootId = ref<number | null>(activeRoot.value?.id ?? null)
const maintainRoot = computed(
  () => library.roots.find((root) => root.id === maintainRootId.value) ?? null,
)
const maintainBusy = computed(() => !!job.running || job.queue.length > 0)
const runningRootName = computed(
  () => library.roots.find((root) => root.id === job.running?.rootId)?.name ?? '',
)

// 根目录列表变化（移除/刷新）时收敛当前选择；优先保持所选目录，其次当前浏览目录
watch(
  () => library.roots.map((root) => root.id),
  (ids) => {
    if (maintainRootId.value !== null && ids.includes(maintainRootId.value)) return
    const activeId = activeRoot.value?.id
    maintainRootId.value =
      activeId != null && ids.includes(activeId) ? activeId : (ids[0] ?? null)
  },
  { immediate: true },
)

function runMaintenance(mode: Exclude<CacheJobMode, 'rebuild'>): void {
  const root = maintainRoot.value
  if (!root || maintainBusy.value) return
  if (enqueue(root.id, mode)) {
    toast.info(`开始${MODE_LABELS[mode]}「${root.name}」`)
  }
}

function requestRebuild(): void {
  const root = maintainRoot.value
  if (!root || maintainBusy.value) return
  emit('rebuild', root)
}
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      title="缓存"
      desc="缩略图缓存参数与维护工具，修改后自动保存并在重建缓存时生效。"
      :keys="['thumbWidth', 'thumbQuality', 'workers']"
    />

    <SettingCard title="缩略图缓存">
      <div class="field">
        <div class="field-head">
          <label>缩略图最大宽度</label>
          <span class="field-value">{{ thumbWidth }} px</span>
        </div>
        <div class="field-row">
          <el-slider
            v-model="thumbWidth"
            :min="64"
            :max="4096"
            :step="32"
            :show-tooltip="false"
            aria-label="缩略图最大宽度"
          />
          <el-input-number
            v-model="thumbWidth"
            :min="64"
            :max="4096"
            :step="16"
            controls-position="right"
            class="num-input"
          />
        </div>
        <p class="field-hint">原图宽度超过该值时等比缩小；否则按原尺寸转码 WebP。</p>
      </div>

      <div class="field">
        <div class="field-head">
          <label>WebP 编码质量</label>
          <span class="field-value">{{ thumbQuality }}</span>
        </div>
        <div class="field-row">
          <el-slider
            v-model="thumbQuality"
            :min="1"
            :max="100"
            :step="1"
            :show-tooltip="false"
            aria-label="WebP 编码质量"
          />
          <el-input-number
            v-model="thumbQuality"
            :min="1"
            :max="100"
            :step="1"
            controls-position="right"
            class="num-input"
          />
        </div>
        <p class="field-hint">1–100 · 默认 80 · 数值越低体积越小</p>
      </div>

      <div class="field">
        <div class="field-head">
          <label>并发 worker 数</label>
          <span class="field-value">{{ workers === 0 ? '自动' : workers }}</span>
        </div>
        <div class="field-row">
          <el-input-number
            v-model="workers"
            :min="0"
            :max="64"
            :step="1"
            controls-position="right"
            class="num-input"
            aria-label="并发 worker 数"
          />
          <span class="unit">0 = 按 CPU 核心数</span>
        </div>
        <p class="field-hint">
          大图较多或内存紧张时调小；GIF 缩略图取首帧，灯箱保留完整动画。
        </p>
      </div>
    </SettingCard>

    <SettingCard title="维护工具">
      <div class="field maintain-root-field">
        <div class="field-head">
          <label>维护文件夹</label>
          <span v-if="maintainRoot" class="field-value">
            {{ maintainRoot.thumbCount }} / {{ maintainRoot.imageCount }} 张已缓存
          </span>
        </div>
        <el-select
          v-model="maintainRootId"
          class="maintain-select"
          placeholder="选择要维护的文件夹"
          :disabled="library.roots.length === 0 || maintainBusy"
          aria-label="维护文件夹"
        >
          <el-option v-for="root in library.roots" :key="root.id" :value="root.id" :label="root.name">
            <span class="maintain-option" :title="root.path">
              <span class="maintain-option-name">{{ root.name }}</span>
              <span class="maintain-option-meta">{{ root.thumbCount }} / {{ root.imageCount }}</span>
            </span>
          </el-option>
        </el-select>
      </div>

      <div class="maintain-actions" role="group" aria-label="缓存维护工具">
        <el-button
          type="primary"
          plain
          :disabled="!maintainRoot || maintainBusy"
          @click="runMaintenance('update')"
        >
          更新索引
        </el-button>
        <el-button
          type="warning"
          plain
          :disabled="!maintainRoot || maintainBusy"
          @click="requestRebuild"
        >
          重建缓存
        </el-button>
        <el-button
          type="info"
          plain
          :disabled="!maintainRoot || maintainBusy"
          @click="runMaintenance('scan-cache')"
        >
          扫描缓存
        </el-button>
        <el-button
          type="danger"
          plain
          :disabled="!maintainRoot || maintainBusy"
          @click="runMaintenance('clean')"
        >
          清理缓存
        </el-button>
        <span v-if="maintainBusy" class="maintain-busy" role="status">
          {{ runningRootName ? `任务运行中 · ${runningRootName}` : '任务运行中' }}
        </span>
      </div>

      <p class="field-hint maintain-hint">
        <b>更新索引</b>：增量扫描新增、修改、删除的图片并补齐缺失缩略图；
        <b>重建缓存</b>：按当前设置重新生成全部缩略图并覆盖已有缓存；
        <b>扫描缓存</b>：从已有 .imagin_cache/thumbs 回填索引，不重新生成缩略图；
        <b>清理缓存</b>：移除源图已不存在的索引记录与孤儿缩略图文件。
      </p>
    </SettingCard>

    <p class="dialog-hint">
      修改自动保存，重建缓存时生效；更新索引只处理新增、变更和缺失的缩略图。
    </p>

    <div class="settings-actions">
      <span v-if="saved" class="cache-status" role="status" aria-live="polite">
        已保存 · 重建缓存后生效
      </span>
      <el-button type="primary" :loading="saving" @click="saveCacheNow">
        {{ saving ? '保存中' : '保存设置' }}
      </el-button>
    </div>
  </div>
</template>

<style scoped>
.maintain-root-field {
  margin-bottom: var(--s3);
}

.maintain-select {
  width: 100%;
}

.maintain-option {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--s3);
}

.maintain-option-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.maintain-option-meta {
  flex-shrink: 0;
  font-size: 12px;
  color: var(--el-text-color-secondary);
}

.maintain-actions {
  display: flex;
  align-items: center;
  gap: var(--s2);
  flex-wrap: wrap;
  padding-bottom: var(--s2);
}

.maintain-busy {
  margin-left: var(--s1);
  font-size: 12px;
  color: var(--el-color-primary);
}

.maintain-hint {
  line-height: 1.7;
}

.maintain-hint b {
  font-weight: 600;
  color: var(--el-text-color-regular);
}
</style>
