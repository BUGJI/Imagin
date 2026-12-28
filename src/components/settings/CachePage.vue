<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { CircleCheck } from 'lucide-vue-next'

import type { CacheJobMode, RootInfo } from '../../api/types'
import { t } from '../../i18n'
import { enqueue, job } from '../../stores/job'
import { activeRoot, library } from '../../stores/library'
import { rootDisplayName } from '../../stores/rootPrefs'
import { useSetting } from '../../stores/settings'
import { toast } from '../../stores/toast'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
import SettingSlider from './SettingSlider.vue'

const emit = defineEmits<{
  (e: 'rebuild', root: RootInfo): void
}>()

const saved = ref(false)

function markSaved(): void {
  saved.value = true
}

const thumbWidth = useSetting('thumbWidth', { debounce: 500, onSaved: markSaved })
const thumbQuality = useSetting('thumbQuality', { debounce: 500, onSaved: markSaved })
const decodeMemoryBudgetMb = useSetting('decodeMemoryBudgetMb', {
  debounce: 500,
  onSaved: markSaved,
})

watch([thumbWidth, thumbQuality, decodeMemoryBudgetMb], () => {
  saved.value = false
})

// ---------- 维护工具（更新索引 / 重建缓存 / 扫描缓存 / 清理缓存） ----------

const maintainRootId = ref<number | null>(activeRoot.value?.id ?? null)
const maintainRoot = computed(
  () => library.roots.find((root) => root.id === maintainRootId.value) ?? null,
)
const maintainBusy = computed(() => !!job.running || job.queue.length > 0)
const canMaintain = computed(() => !!maintainRoot.value?.available && !maintainBusy.value)
const runningRootName = computed(() => {
  const root = library.roots.find((item) => item.id === job.running?.rootId)
  return root ? rootDisplayName(root) : ''
})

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
  if (!root || !canMaintain.value) return
  if (enqueue(root.id, mode)) {
    toast.info(
      t(`settings.cachePage.started.${mode}`, { name: rootDisplayName(root) }),
    )
  }
}

function requestRebuild(): void {
  const root = maintainRoot.value
  if (!root || !canMaintain.value) return
  emit('rebuild', root)
}
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      :title="t('settings.pages.cache')"
      :keys="['thumbWidth', 'thumbQuality', 'decodeMemoryBudgetMb']"
    />

    <SettingCard
      :title="t('settings.cachePage.thumbCard')"
      :desc="t('settings.cachePage.thumbCardDesc')"
    >
      <SettingRow
        :label="t('settings.cachePage.thumbWidth')"
        :desc="t('settings.cachePage.thumbWidthDesc')"
        setting-key="thumbWidth"
      >
        <SettingSlider
          v-model="thumbWidth"
          :min="64"
          :max="4096"
          :step="32"
          :precision="0"
          suffix="px"
          :aria-label="t('settings.cachePage.thumbWidth')"
        />
      </SettingRow>
      <SettingRow
        :label="t('settings.cachePage.thumbQuality')"
        :desc="t('settings.cachePage.thumbQualityDesc')"
        setting-key="thumbQuality"
      >
        <SettingSlider
          v-model="thumbQuality"
          :min="1"
          :max="100"
          :step="1"
          :precision="0"
          :aria-label="t('settings.cachePage.thumbQuality')"
        />
      </SettingRow>
      <SettingRow
        :label="t('settings.cachePage.memory')"
        :desc="t('settings.cachePage.memoryDesc')"
        setting-key="decodeMemoryBudgetMb"
      >
        <div class="setting-inline">
          <el-input-number
            v-model="decodeMemoryBudgetMb"
            :min="64"
            :max="16384"
            :step="64"
            :precision="0"
            controls-position="right"
            class="num-input"
            :aria-label="t('settings.cachePage.memory')"
          />
          <span class="setting-inline-note">MB</span>
        </div>
      </SettingRow>
    </SettingCard>

    <Transition name="fade">
      <p v-if="saved" class="cache-status" role="status" aria-live="polite">
        <CircleCheck :size="14" />
        <span>{{ t('settings.cachePage.saved') }}</span>
      </p>
    </Transition>

    <SettingCard
      :title="t('settings.cachePage.toolsCard')"
      :desc="t('settings.cachePage.toolsCardDesc')"
    >
      <div class="field maintain-root-field">
        <div class="field-head">
          <label>{{ t('settings.cachePage.maintainFolder') }}</label>
          <span v-if="maintainRoot && !maintainRoot.available" class="field-value">
            {{ t('common.pathUnavailable') }}
          </span>
          <span v-else-if="maintainRoot" class="field-value">
            {{
              t('settings.cachePage.cachedProgress', {
                cached: maintainRoot.thumbCount,
                total: maintainRoot.imageCount,
              })
            }}
          </span>
        </div>
        <el-select
          v-model="maintainRootId"
          class="maintain-select"
          :placeholder="t('settings.cachePage.placeholder')"
          :disabled="library.roots.length === 0 || maintainBusy"
          :aria-label="t('settings.cachePage.maintainFolder')"
        >
          <el-option
            v-for="root in library.roots"
            :key="root.id"
            :value="root.id"
            :label="rootDisplayName(root)"
          >
            <span class="maintain-option" :title="root.path">
              <span class="maintain-option-name">{{ rootDisplayName(root) }}</span>
              <span class="maintain-option-meta">{{ root.thumbCount }} / {{ root.imageCount }}</span>
            </span>
          </el-option>
        </el-select>
      </div>

      <div
        class="maintain-actions"
        role="group"
        :aria-label="t('settings.cachePage.toolsAria')"
      >
        <el-button
          type="primary"
          :disabled="!canMaintain"
          @click="runMaintenance('update')"
        >
          {{ t('common.updateIndex') }}
        </el-button>
        <el-button :disabled="!canMaintain" @click="requestRebuild">
          {{ t('common.rebuildCache') }}
        </el-button>
        <el-button
          :disabled="!canMaintain"
          @click="runMaintenance('scan-cache')"
        >
          {{ t('common.scanCache') }}
        </el-button>
        <el-button
          type="danger"
          plain
          :disabled="!canMaintain"
          @click="runMaintenance('clean')"
        >
          {{ t('common.cleanCache') }}
        </el-button>
        <span v-if="maintainBusy" class="maintain-busy" role="status">
          {{
            runningRootName
              ? t('settings.cachePage.runningRoot', { name: runningRootName })
              : t('settings.cachePage.running')
          }}
        </span>
      </div>
    </SettingCard>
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
</style>
