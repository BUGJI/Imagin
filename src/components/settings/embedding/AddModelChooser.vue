<script setup lang="ts">
import { computed, reactive, ref } from 'vue'
import { ElMessageBox } from 'element-plus'
import { Download, ExternalLink, Plus, Search } from 'lucide-vue-next'

import { openWebUrl } from '../../../api/backend'
import type {
  EmbeddingPreset,
  EmbeddingProfileConfig,
  EmbeddingTemplate,
  LocalPackInfo,
  RerankPreset,
  VerificationState,
} from '../../../api/types'
import { t } from '../../../i18n'
import { devOptions, embeddingVerificationTools } from '../../../stores/preferences'
import {
  activeProfile,
  cancelLocalModelDownload,
  downloadLocalModel,
  embedding,
  embeddingProfileId,
  isLocalProfile,
  localConfigFromPack,
  localModelBusy,
  removeLocalModel,
  rerankConfigFromTemplate,
  rerankProfileId,
  saveProfile,
  saveRerankProfile,
  setActiveProfile,
  testProfile,
  useLocalPack,
} from '../../../stores/embedding'
import { toast } from '../../../stores/toast'
import { recommendedMinSimilarity } from '../../../utils/minSimilarity'
import { formatBytes } from '../../../utils/format'

const props = defineProps<{
  tab: 'embedding' | 'rerank'
}>()
const emit = defineEmits<{
  (e: 'custom-embedding'): void
  (e: 'custom-rerank'): void
  (e: 'saved', target: { kind: 'embedding' | 'rerank'; id: string }): void
}>()

const presets = computed<EmbeddingPreset[]>(() => embedding.catalog?.embeddingPresets ?? [])
const localPacks = computed<LocalPackInfo[]>(() => embedding.catalog?.localPacks ?? [])
const rerankPresetList = computed<RerankPreset[]>(() => embedding.catalog?.rerankPresets ?? [])
const query = ref('')
const testResults = reactive<Record<string, string>>({})
const busyState = reactive<Record<string, boolean>>({})

function matchesSearch(parts: Array<string | null | undefined>): boolean {
  const needle = query.value.trim().toLowerCase()
  if (!needle) return true
  return parts.some((part) => (part ?? '').toLowerCase().includes(needle))
}

function verificationLabel(state: VerificationState | string | undefined): string {
  if (state === 'qualityVerified') return t('embedding.verificationQuality')
  if (state === 'endpointVerified') return t('embedding.verificationEndpoint')
  return t('embedding.verificationUnverified')
}

function verificationClass(state: VerificationState | string | undefined): string {
  if (state === 'qualityVerified') return 'verified'
  if (state === 'endpointVerified') return 'endpoint'
  return 'unverified'
}

function verificationTime(parts: Array<string | null | undefined>): string {
  const value = parts.find((item) => !!item)
  return value ? value : ''
}

const filteredPacks = computed(() =>
  localPacks.value.filter((pack) =>
    matchesSearch([pack.displayName, pack.id, pack.version, pack.license?.name]),
  ),
)
const filteredPresets = computed(() =>
  presets.value.filter((preset) =>
    matchesSearch([preset.name, preset.model, preset.id, preset.deploymentRevision]),
  ),
)
const filteredRerankPresets = computed(() =>
  rerankPresetList.value.filter((preset) =>
    matchesSearch([preset.name, preset.model, preset.id, preset.deploymentRevision]),
  ),
)
const hasAddResults = computed(() =>
  props.tab === 'rerank'
    ? filteredRerankPresets.value.length > 0
    : filteredPacks.value.length > 0 || filteredPresets.value.length > 0,
)

function embeddingConfigFromPreset(preset: EmbeddingPreset): EmbeddingProfileConfig {
  const template: EmbeddingTemplate = {
    schemaVersion: preset.schemaVersion,
    id: preset.id,
    name: preset.name,
    modalities: [...preset.modalities],
    model: preset.model,
    deploymentRevision: preset.deploymentRevision,
    defaults: JSON.parse(JSON.stringify(preset.defaults)),
    request: JSON.parse(JSON.stringify(preset.request)),
    response: JSON.parse(JSON.stringify(preset.response)),
    docsUrl: preset.docsUrl ?? null,
    verifiedAt: preset.verifiedAt ?? null,
    endpointVerifiedAt: preset.endpointVerifiedAt ?? null,
    qualityVerifiedAt: preset.qualityVerifiedAt ?? null,
    verificationSummary: preset.verificationSummary ?? null,
    thresholdCalibration: preset.thresholdCalibration ?? null,
  }
  return {
    kind: 'remote',
    source: 'preset',
    presetId: preset.id,
    template,
    model: template.model,
    deploymentRevision: template.deploymentRevision,
    dim: template.defaults.dim,
    queryInstruction: template.defaults.queryInstruction,
    docInstruction: template.defaults.docInstruction,
    maxSide: template.defaults.maxSide,
    format: template.defaults.format,
    quality: template.defaults.quality,
    minSimilarity: recommendedMinSimilarity(preset.recommendedMinSimilarity),
    localPack: null,
  }
}

async function usePreset(preset: EmbeddingPreset): Promise<void> {
  const key = `preset:${preset.id}`
  if (busyState[key]) return
  busyState[key] = true
  try {
    const result = await saveProfile({
      name: preset.name,
      config: embeddingConfigFromPreset(preset),
    })
    if (!embeddingProfileId.value) await setActiveProfile(result.profile.id)
    toast.success(t('embedding.profileSaved', { name: preset.name }))
    emit('saved', { kind: 'embedding', id: result.profile.id })
  } catch (err) {
    toast.error(err)
  } finally {
    busyState[key] = false
  }
}

function packProgressPercent(pack: LocalPackInfo): number {
  return pack.total > 0 ? Math.min(100, Math.floor((pack.downloaded * 100) / pack.total)) : 0
}

async function onDownloadLocal(pack: LocalPackInfo): Promise<void> {
  if (localModelBusy[pack.id]) return
  try {
    await downloadLocalModel(pack.id)
    toast.success(t('embedding.localDownloaded', { name: pack.displayName }))
  } catch (err) {
    const code = (err as { code?: string } | null)?.code
    if (code === 'embeddingModelCancelled') toast.info(t('errors.embeddingModelCancelled'))
    else toast.error(err)
  }
}

async function onCancelLocalDownload(): Promise<void> {
  try {
    await cancelLocalModelDownload()
  } catch (err) {
    toast.error(err)
  }
}

async function onRemoveLocal(pack: LocalPackInfo): Promise<void> {
  try {
    await ElMessageBox.confirm(
      t('embedding.removeLocalHint', { name: pack.displayName }),
      t('embedding.removeLocal'),
      {
        confirmButtonText: t('embedding.removeLocal'),
        cancelButtonText: t('common.cancel'),
        confirmButtonClass: 'el-button--danger',
        type: 'warning',
      },
    )
  } catch {
    return
  }
  try {
    await removeLocalModel(pack.id)
    toast.success(t('embedding.localRemoved', { name: pack.displayName }))
  } catch (err) {
    toast.error(err)
  }
}

function isActiveLocalPack(pack: LocalPackInfo): boolean {
  const profile = activeProfile.value
  if (!profile || !isLocalProfile(profile)) return false
  return (
    profile.config.localPack?.id === pack.id &&
    profile.config.localPack?.version === pack.version
  )
}

async function openDocs(url: string | null | undefined): Promise<void> {
  if (!url) return
  try {
    await openWebUrl(url)
  } catch (err) {
    toast.error(err)
  }
}

async function onUseLocalPack(pack: LocalPackInfo): Promise<void> {
  const key = `local-use:${pack.id}`
  if (busyState[key]) return
  busyState[key] = true
  try {
    const result = await useLocalPack(pack)
    if (embeddingProfileId.value !== result.profile.id) await setActiveProfile(result.profile.id)
    toast.success(t('embedding.profileSaved', { name: result.profile.name }))
    emit('saved', { kind: 'embedding', id: result.profile.id })
  } catch (err) {
    toast.error(err)
  } finally {
    busyState[key] = false
  }
}

async function onTestLocalPack(pack: LocalPackInfo): Promise<void> {
  const key = `local-test:${pack.id}`
  if (busyState[key]) return
  busyState[key] = true
  try {
    const result = await testProfile({
      name: pack.displayName,
      config: localConfigFromPack(pack),
    })
    const text = t('embedding.testOk', {
      dim: result.dim,
      image: result.imageMs,
      text: result.textMs,
    })
    testResults[`local:${pack.id}`] = text
    toast.success(text)
  } catch (err) {
    toast.error(err)
  } finally {
    busyState[key] = false
  }
}

async function useRerankPreset(preset: RerankPreset): Promise<void> {
  const key = `rerank-preset:${preset.id}`
  if (busyState[key]) return
  busyState[key] = true
  try {
    const result = await saveRerankProfile({
      name: preset.name,
      config: rerankConfigFromTemplate(preset),
    })
    if (!rerankProfileId.value) rerankProfileId.value = result.profile.id
    toast.success(t('embedding.rerankProfileSaved', { name: preset.name }))
    emit('saved', { kind: 'rerank', id: result.profile.id })
  } catch (err) {
    toast.error(err)
  } finally {
    busyState[key] = false
  }
}

function openCustomFromAdd(): void {
  emit('custom-embedding')
}

function openRerankCustomFromAdd(): void {
  emit('custom-rerank')
}
</script>

<template>
  <div class="embedding-add-model">
    <div class="embedding-add-toolbar">
      <el-input
        v-model="query"
        :placeholder="t('embedding.searchModels')"
        :aria-label="t('embedding.searchModels')"
        clearable
      >
        <template #prefix>
          <Search :size="14" aria-hidden="true" />
        </template>
      </el-input>
    </div>
    <div v-if="!hasAddResults" class="settings-desc embedding-add-empty">
      {{ t('embedding.noSearchResults') }}
    </div>

    <template v-if="props.tab === 'embedding'">
      <section v-if="filteredPacks.length" class="embedding-add-group">
        <div class="embedding-old-title">{{ t('embedding.localPacks') }}</div>
        <div class="embedding-preset-grid">
          <article v-for="pack in filteredPacks" :key="pack.id" class="embedding-preset">
            <div class="embedding-preset-head">
              <strong>{{ pack.displayName }}</strong>
              <div class="embedding-preset-head-side">
                <span
                  class="embedding-tag"
                  :class="{ warn: !pack.installed }"
                >
                  {{ pack.installed ? t('embedding.installed') : t('embedding.notInstalled') }}
                </span>
                <span
                  v-if="devOptions && embeddingVerificationTools"
                  class="embedding-tag"
                  :class="verificationClass(pack.verificationState)"
                  :title="pack.verificationSummary ?? undefined"
                >
                  {{ verificationLabel(pack.verificationState) }}
                </span>
                <span v-if="isActiveLocalPack(pack)" class="embedding-tag current">
                  {{ t('embedding.inUse') }}
                </span>
                <button
                  v-if="pack.docsUrl"
                  type="button"
                  class="embedding-doc-link"
                  :title="pack.docsUrl"
                  @click="openDocs(pack.docsUrl)"
                >
                  <ExternalLink :size="13" aria-hidden="true" />
                  <span>{{ t('embedding.docsLink') }}</span>
                </button>
              </div>
            </div>
            <div class="settings-desc">
              {{ pack.id }} · {{ pack.version }} · {{ t('embedding.dimShort', { dim: pack.dim }) }} ·
              {{ formatBytes(pack.total) }}
              <template v-if="pack.license"> · {{ pack.license.name }}</template>
              · {{ t('embedding.local') }}
            </div>
            <div class="settings-desc">
              {{ t('embedding.recommendedThresholdShort', { value: pack.recommendedMinSimilarity.toFixed(2) }) }}
              <template v-if="devOptions && embeddingVerificationTools && verificationTime([pack.qualityVerifiedAt, pack.endpointVerifiedAt, pack.verifiedAt])">
                · {{ t('embedding.verifiedAtShort', { time: verificationTime([pack.qualityVerifiedAt, pack.endpointVerifiedAt, pack.verifiedAt]) }) }}
              </template>
              <template v-if="devOptions && embeddingVerificationTools && pack.thresholdCalibration">
                · {{
                  pack.thresholdCalibration.source === 'evaluated'
                    ? t('embedding.thresholdCalibrationSourceEvaluated')
                    : t('embedding.thresholdCalibrationSourceProvisional')
                }}
              </template>
            </div>
            <div v-if="devOptions && embeddingVerificationTools && pack.verificationSummary" class="settings-desc">
              {{ pack.verificationSummary }}
            </div>
            <div
              v-if="pack.downloading || (localModelBusy[pack.id] && !pack.installed)"
              class="embedding-download"
            >
              <el-progress :percentage="packProgressPercent(pack)" />
              <el-button v-if="pack.downloading" size="small" @click="onCancelLocalDownload()">
                {{ t('common.cancel') }}
              </el-button>
              <span v-else class="settings-desc">{{ t('embedding.localPreparing') }}</span>
            </div>
            <div class="embedding-preset-actions">
              <template v-if="pack.installed">
                <el-button
                  size="small"
                  :loading="busyState[`local-test:${pack.id}`]"
                  @click="onTestLocalPack(pack)"
                >
                  {{ t('embedding.test') }}
                </el-button>
                <el-button
                  v-if="!isActiveLocalPack(pack)"
                  size="small"
                  type="primary"
                  :loading="busyState[`local-use:${pack.id}`]"
                  @click="onUseLocalPack(pack)"
                >
                  {{ t('embedding.useLocalPack') }}
                </el-button>
                <el-button size="small" type="danger" text @click="onRemoveLocal(pack)">
                  {{ t('embedding.removeLocal') }}
                </el-button>
              </template>
              <el-button
                v-else-if="!pack.downloading && !localModelBusy[pack.id]"
                size="small"
                type="primary"
                @click="onDownloadLocal(pack)"
              >
                <Download :size="14" />&nbsp;{{ t('embedding.downloadLocal') }}
              </el-button>
            </div>
            <div v-if="testResults[`local:${pack.id}`]" class="embedding-test ok">
              {{ testResults[`local:${pack.id}`] }}
            </div>
          </article>
        </div>
      </section>

      <section v-if="filteredPresets.length" class="embedding-add-group">
        <div class="embedding-old-title">{{ t('embedding.remotePresets') }}</div>
        <div class="embedding-preset-grid">
          <article v-for="preset in filteredPresets" :key="preset.id" class="embedding-preset">
            <div class="embedding-preset-head">
              <strong>{{ preset.name }}</strong>
              <div class="embedding-preset-head-side">
                <span
                  v-if="devOptions && embeddingVerificationTools"
                  class="embedding-tag"
                  :class="verificationClass(preset.verificationState)"
                  :title="preset.verificationSummary ?? undefined"
                >
                  {{ verificationLabel(preset.verificationState) }}
                </span>
                <button
                  v-if="preset.docsUrl"
                  type="button"
                  class="embedding-doc-link"
                  :title="preset.docsUrl"
                  @click="openDocs(preset.docsUrl)"
                >
                  <ExternalLink :size="13" aria-hidden="true" />
                  <span>{{ t('embedding.docsLink') }}</span>
                </button>
              </div>
            </div>
            <div class="settings-desc">
              {{ preset.model }} · {{ t('embedding.supportsImage') }} · {{ t('embedding.remote') }}
            </div>
            <div class="settings-desc">
              {{ t('embedding.recommendedThresholdShort', { value: preset.recommendedMinSimilarity.toFixed(2) }) }}
              <template v-if="devOptions && embeddingVerificationTools && verificationTime([preset.qualityVerifiedAt, preset.endpointVerifiedAt, preset.verifiedAt])">
                · {{ t('embedding.verifiedAtShort', { time: verificationTime([preset.qualityVerifiedAt, preset.endpointVerifiedAt, preset.verifiedAt]) }) }}
              </template>
              <template v-if="devOptions && embeddingVerificationTools && preset.thresholdCalibration">
                · {{
                  preset.thresholdCalibration.source === 'evaluated'
                    ? t('embedding.thresholdCalibrationSourceEvaluated')
                    : t('embedding.thresholdCalibrationSourceProvisional')
                }}
              </template>
            </div>
            <div v-if="devOptions && embeddingVerificationTools && preset.verificationSummary" class="settings-desc">
              {{ preset.verificationSummary }}
            </div>
            <div class="embedding-preset-actions">
              <el-button
                size="small"
                type="primary"
                :loading="busyState[`preset:${preset.id}`]"
                @click="usePreset(preset)"
              >
                {{ t('embedding.usePreset') }}
              </el-button>
            </div>
          </article>
        </div>
      </section>

      <div class="embedding-add-footer">
        <el-button @click="openCustomFromAdd">
          <Plus :size="14" />&nbsp;{{ t('embedding.newCustom') }}
        </el-button>
      </div>
    </template>

    <template v-else>
      <section v-if="filteredRerankPresets.length" class="embedding-add-group">
        <div class="embedding-old-title">{{ t('embedding.rerankPresets') }}</div>
        <div class="embedding-preset-grid">
          <article
            v-for="preset in filteredRerankPresets"
            :key="preset.id"
            class="embedding-preset"
          >
            <div class="embedding-preset-head">
              <strong>{{ preset.name }}</strong>
              <button
                v-if="preset.docsUrl"
                type="button"
                class="embedding-doc-link"
                :title="preset.docsUrl"
                @click="openDocs(preset.docsUrl)"
              >
                <ExternalLink :size="13" aria-hidden="true" />
                <span>{{ t('embedding.docsLink') }}</span>
              </button>
            </div>
            <div class="settings-desc">
              {{ preset.model }} · {{ t('embedding.remote') }} · {{ t('embedding.rerankLabel') }}
            </div>
            <div class="embedding-preset-actions">
              <el-button
                size="small"
                type="primary"
                :loading="busyState[`rerank-preset:${preset.id}`]"
                @click="useRerankPreset(preset)"
              >
                {{ t('embedding.usePreset') }}
              </el-button>
            </div>
          </article>
        </div>
      </section>

      <div class="embedding-add-footer">
        <el-button @click="openRerankCustomFromAdd">
          <Plus :size="14" />&nbsp;{{ t('embedding.newCustomRerank') }}
        </el-button>
      </div>
    </template>
  </div>
</template>