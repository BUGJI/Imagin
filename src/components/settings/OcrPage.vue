<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { ElMessageBox } from 'element-plus'
import { Download, ScanText } from 'lucide-vue-next'

import * as api from '../../api/backend'
import type { OcrMode, OcrStats } from '../../api/types'
import { t } from '../../i18n'
import { enqueue, job } from '../../stores/job'
import { library } from '../../stores/library'
import {
  changeModel, changingModel, downloadPercent, model, ocrAuto, ocrConfidence, ocrEnabled,
  ocrThreads, refreshModel, savedThreshold,
} from '../../stores/ocr'
import { rootDisplayName } from '../../stores/rootPrefs'
import { flushSetting } from '../../stores/settings'
import { toast } from '../../stores/toast'
import { formatBytes } from '../../utils/format'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'
import SettingSlider from './SettingSlider.vue'

const selected = ref<number | null>(library.activeRootId)
const root = computed(() => library.roots.find((r) => r.id === selected.value))
const stats = ref<OcrStats | null>(null)
const busy = computed(() => !!job.running || job.queue.length > 0)
const ready = computed(() => ocrEnabled.value && model.value?.installed && !changingModel.value)
const downloading = computed(() => model.value?.downloading || (changingModel.value && !model.value?.installed))

onMounted(() => { void refreshModel().catch(toast.error) })
watch(() => library.roots, (roots) => {
  if (!root.value) selected.value = roots.find((r) => r.available)?.id ?? null
}, { immediate: true })

watch([root, () => job.lastDone, savedThreshold], async ([r], _, onCleanup) => {
  stats.value = null
  if (!r?.available) return
  let current = true
  onCleanup(() => { current = false })
  try {
    const result = await api.ocrStats(r.id)
    if (current) stats.value = result
  } catch (err) {
    if (current) toast.error(err)
  }
}, { immediate: true })

async function run(mode: OcrMode): Promise<void> {
  const r = root.value
  if (!r?.available || busy.value) return
  if (mode === 'ocr-clear') {
    try {
      await ElMessageBox.confirm(t('ocr.clearHint', { name: rootDisplayName(r) }), t('jobs.modes.ocr-clear'), {
        confirmButtonText: t('jobs.modes.ocr-clear'),
        cancelButtonText: t('common.cancel'),
        confirmButtonClass: 'el-button--danger',
        type: 'warning',
      })
    } catch { return }
  } else if (!ready.value || !await flushSetting('ocrMinConfidence')) return
  if (!busy.value && root.value?.id === r.id) enqueue(r.id, mode)
}
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      :title="t('settings.pages.ocr')"
      :keys="['ocrEnabled', 'ocrAutoAfterUpdate', 'ocrMinConfidence', 'ocrThreads']"
    />
    <SettingCard>
      <SettingRow :label="t('ocr.enabled')" :desc="t('ocr.privacy')" setting-key="ocrEnabled">
        <el-switch v-model="ocrEnabled" :aria-label="t('ocr.enabled')" />
      </SettingRow>
      <SettingRow :label="t('ocr.pack')">
        <template #desc>
          {{ t('ocr.provider') }} · {{ formatBytes(model?.total ?? 21510548) }} · Apache-2.0
          <div>{{ t('ocr.keep') }}</div>
        </template>
        <div v-if="downloading" class="ocr-download">
          <el-progress :percentage="downloadPercent" />
          <el-button size="small" @click="api.cancelOcrDownload().catch(toast.error)">
            {{ t('common.cancel') }}
          </el-button>
        </div>
        <div v-else-if="model?.installed" class="ocr-download">
          <span class="ocr-installed">{{ t('ocr.installed') }}</span>
          <el-button :disabled="busy || changingModel" @click="changeModel(false)">{{ t('ocr.remove') }}</el-button>
        </div>
        <el-button v-else type="primary" :disabled="!model" @click="changeModel(true)">
          <Download :size="14" />&nbsp;{{ t('ocr.download') }}
        </el-button>
      </SettingRow>
    </SettingCard>

    <SettingCard :title="t('ocr.library')">
      <SettingRow :label="t('ocr.folder')">
        <el-select v-model="selected" style="width: 230px" :aria-label="t('ocr.folder')" :placeholder="t('ocr.noRoot')">
          <el-option v-for="r in library.roots" :key="r.id" :value="r.id"
            :label="rootDisplayName(r)" :disabled="!r.available" :title="r.path" />
        </el-select>
      </SettingRow>
      <div v-if="root?.available && stats" class="ocr-stats">
        <div class="ocr-summary">
          <strong>{{ t('ocr.done', { count: stats.recognized, total: root.imageCount }) }}</strong>
          <span>{{ t('ocr.stats', { found: stats.withText, pending: stats.pending, failed: stats.failed }) }}</span>
        </div>
        <el-progress :percentage="root.imageCount ? Math.min(100, stats.recognized * 100 / root.imageCount) : 0"
          :show-text="false" :stroke-width="5" />
        <div class="ocr-actions">
          <el-button type="primary" :disabled="!ready || busy || !stats.pending" @click="run('ocr')">
            <ScanText :size="15" />&nbsp;{{ t('jobs.modes.ocr') }}
          </el-button>
          <el-button :disabled="!ready || busy || !root.imageCount" @click="run('ocr-rebuild')">
            {{ t('jobs.modes.ocr-rebuild') }}
          </el-button>
          <el-button type="danger" text :disabled="busy || !(stats.recognized || stats.failed)" @click="run('ocr-clear')">
            {{ t('jobs.modes.ocr-clear') }}
          </el-button>
        </div>
        <div class="settings-desc">{{ t(!root.imageCount ? 'ocr.indexFirst' : !ready ? 'ocr.needModel' : 'ocr.searchHint') }}</div>
      </div>
      <SettingRow :label="t('ocr.auto')" :desc="t('ocr.autoHint')" setting-key="ocrAutoAfterUpdate">
        <el-switch v-model="ocrAuto" :disabled="!ocrEnabled" :aria-label="t('ocr.auto')" />
      </SettingRow>
    </SettingCard>

    <SettingCard :title="t('ocr.controls')">
      <SettingRow :label="t('ocr.threshold')" :desc="t('ocr.thresholdHint')" setting-key="ocrMinConfidence">
        <SettingSlider v-model="ocrConfidence" :min="0" :max="100" suffix="%" :aria-label="t('ocr.threshold')" />
      </SettingRow>
      <SettingRow :label="t('ocr.threads')" :desc="t('ocr.threadHint')" setting-key="ocrThreads">
        <el-input-number v-model="ocrThreads" :min="1" :max="4" :precision="0" :aria-label="t('ocr.threads')" />
      </SettingRow>
    </SettingCard>
  </div>
</template>

<style scoped>
.ocr-installed { color: var(--accent); font-size: 13px; }
.ocr-stats { padding: var(--s3) 0; }
.ocr-summary, .ocr-actions, .ocr-download {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--s2);
}
.ocr-summary {
  justify-content: space-between;
  margin-bottom: var(--s2);
  font-size: 13px;
}
.ocr-summary span { color: var(--text-2); }
.ocr-actions { margin: var(--s3) 0 var(--s2); }
.ocr-actions .el-button { margin: 0; }
.ocr-download .el-progress { width: 155px; }
</style>
