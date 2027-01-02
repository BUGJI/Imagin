<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { ElMessageBox } from 'element-plus'
import { Download, KeyRound, Plus, Sparkles } from 'lucide-vue-next'

import type {
  EmbeddingCatalog,
  EmbeddingPreset,
  EmbeddingProfile,
  EmbeddingProfileConfig,
  EmbeddingTemplate,
  HeaderTemplate,
  LocalPackInfo,
  RerankPreset,
  RerankProfile,
  RerankProfileConfig,
  RerankTemplate,
  RootEmbeddingStats,
} from '../../api/types'
import { t } from '../../i18n'
import {
  activeProfile,
  activeRerankProfile,
  cancelLocalModelDownload,
  clearApiKey,
  clearRerankApiKey,
  deleteProfile,
  deleteRerankProfile,
  downloadLocalModel,
  embedding,
  embeddingAutoAfterUpdate,
  embeddingEnabled,
  embeddingProfileId,
  embeddingReady,
  enqueueEmbed,
  findGrant,
  hasGrant,
  isLocalProfile,
  localConfigFromPack,
  localModelBusy,
  localPackForProfile,
  localPackInstalled,
  notifySessionOnlyKey,
  profileGrants,
  refreshAll,
  refreshStats,
  removeLocalModel,
  rerankConfigFromTemplate,
  rerankMode,
  rerankProfileId,
  rerankTopK,
  saveProfile,
  saveRerankProfile,
  setActiveProfile,
  setApiKey,
  setGrant,
  setRerankApiKey,
  testProfile,
  testRerankProfile,
  useLocalPack,
} from '../../stores/embedding'
import { job } from '../../stores/job'
import { library } from '../../stores/library'
import { rootDisplayName } from '../../stores/rootPrefs'
import { toast } from '../../stores/toast'
import { formatBytes } from '../../utils/format'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'

const selected = ref<number | null>(library.activeRootId)
const root = computed(() => library.roots.find((r) => r.id === selected.value))
const busy = computed(() => !!job.running || job.queue.length > 0)
const catalog = computed<EmbeddingCatalog | null>(() => embedding.catalog)
const profiles = computed<EmbeddingProfile[]>(() => catalog.value?.profiles ?? [])
const presets = computed<EmbeddingPreset[]>(() => catalog.value?.embeddingPresets ?? [])
const localPacks = computed<LocalPackInfo[]>(() => catalog.value?.localPacks ?? [])
const rerankPresetList = computed<RerankPreset[]>(() => catalog.value?.rerankPresets ?? [])
const rerankProfileList = computed<RerankProfile[]>(() => catalog.value?.rerankProfiles ?? [])

const rootStat = computed(() => {
  return embedding.stats?.roots.find((item) => item.rootId === selected.value) ?? null
})
const activeStatsMatch = computed(
  () =>
    !!activeProfile.value &&
    embedding.stats?.profileId === activeProfile.value.id &&
    embedding.stats?.imageKey === activeProfile.value.imageKey,
)
const coverage = computed(() => (activeStatsMatch.value ? rootStat.value : null))
const readyForBuild = computed(() => {
  const profile = activeProfile.value
  const stat = coverage.value
  if (!embeddingEnabled.value || profile === null || stat === null || !stat.available) {
    return false
  }
  if (isLocalProfile(profile)) return localPackInstalled(profile)
  return profile.hasApiKey && hasGrant(profile, 'build', stat.scope)
})
const buildHintKey = computed(() => {
  if (!embeddingEnabled.value) return 'embedding.disabledHint'
  const profile = activeProfile.value
  if (!profile) return 'embedding.needProfile'
  if (isLocalProfile(profile)) {
    return localPackInstalled(profile) ? 'embedding.readyHint' : 'embedding.needLocalPack'
  }
  if (!profile.hasApiKey) return 'embedding.needKey'
  if (!coverage.value || !hasGrant(profile, 'build', coverage.value.scope)) {
    return 'embedding.needBuildGrant'
  }
  return 'embedding.readyHint'
})
const progressPercent = computed(() => {
  const stat = coverage.value
  if (!stat || stat.total === 0) return 0
  return Math.min(100, Math.floor((stat.usable * 100) / stat.total))
})
const activeOrigin = computed(() =>
  activeProfile.value ? originLabel(activeProfile.value) : '',
)
const hasWork = computed(() => {
  const stat = coverage.value
  if (!stat) return false
  return stat.pending > 0 || stat.failed > 0 || stat.refreshFailed > 0
})

function rootStatFor(rootId: number): RootEmbeddingStats | null {
  return embedding.stats?.roots.find((item) => item.rootId === rootId) ?? null
}

function statByScope(scope: string): RootEmbeddingStats | null {
  return embedding.stats?.roots.find((item) => item.scope === scope) ?? null
}
const privateKeyInputs = reactive<Record<string, string>>({})
const testResults = reactive<Record<string, string>>({})
const keyBusy = reactive<Record<string, boolean>>({})
const testBusy = reactive<Record<string, boolean>>({})
const presetBusy = reactive<Record<string, boolean>>({})
const rerankKeyInputs = reactive<Record<string, string>>({})
const rerankTestResults = reactive<Record<string, string>>({})
const rerankKeyBusy = reactive<Record<string, boolean>>({})
const rerankTestBusy = reactive<Record<string, boolean>>({})
const rerankPresetBusy = reactive<Record<string, boolean>>({})
const rerankCaps = reactive<Record<string, number>>({})
const rerankGrantBusy = reactive<Record<string, boolean>>({})

watch(
  () => library.roots,
  (roots) => {
    if (!root.value) selected.value = roots.find((r) => r.available)?.id ?? null
  },
  { immediate: true },
)

watch(
  () => job.lastDone,
  () => {
    void refreshAll().catch(() => {})
  },
)

watch(
  () => embeddingProfileId.value,
  () => {
    void refreshStats().catch(() => {})
  },
)

onMounted(() => {
  void refreshAll().catch((err) => {
    toast.error(err)
  })
})

function copyTemplate(template: EmbeddingTemplate): EmbeddingTemplate {
  return JSON.parse(JSON.stringify(template)) as EmbeddingTemplate
}

function configFromTemplate(
  template: EmbeddingTemplate,
  source: 'preset' | 'custom',
  presetId: string | null,
): EmbeddingProfileConfig {
  const base = copyTemplate(template)
  return {
    kind: 'remote',
    source,
    presetId,
    template: base,
    model: base.model,
    deploymentRevision: base.deploymentRevision,
    dim: base.defaults.dim,
    queryInstruction: base.defaults.queryInstruction,
    docInstruction: base.defaults.docInstruction,
    maxSide: base.defaults.maxSide,
    format: base.defaults.format,
    quality: base.defaults.quality,
    minSimilarity: null,
    localPack: null,
  }
}

function defaultTemplate(): EmbeddingTemplate {
  return {
    schemaVersion: 1,
    id: `custom-${Date.now().toString(36)}`,
    name: t('embedding.customDefaultName'),
    modalities: ['text', 'image'],
    model: 'example-vl',
    deploymentRevision: 'custom-v1',
    defaults: {
      dim: 2048,
      queryInstruction: '',
      docInstruction: '',
      maxSide: 768,
      format: 'jpeg',
      quality: 85,
    },
    request: {
      url: 'https://example.com/v1/embeddings',
      headers: [
        { name: 'Authorization', value: 'Bearer {api_key}' },
        { name: 'Content-Type', value: 'application/json' },
      ],
      imageBody:
        '{"model":"{model}","input":{"image":"{image_data_url}"},"dimensions":{dimensions},"encoding_format":"float"}',
      textBody:
        '{"model":"{model}","input":"{text}","dimensions":{dimensions},"encoding_format":"float"}',
    },
    response: { embeddingPath: 'data[0].embedding' },
  }
}

async function usePreset(preset: EmbeddingPreset): Promise<void> {
  if (presetBusy[preset.id]) return
  presetBusy[preset.id] = true
  try {
    const config = configFromTemplate(preset, 'preset', preset.id)
    const result = await saveProfile({ name: preset.name, config })
    if (!embeddingProfileId.value) await setActiveProfile(result.profile.id)
    toast.success(t('embedding.profileSaved', { name: preset.name }))
  } catch (err) {
    toast.error(err)
  } finally {
    presetBusy[preset.id] = false
  }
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

async function onUseLocalPack(pack: LocalPackInfo): Promise<void> {
  const key = `local:${pack.id}`
  if (presetBusy[key]) return
  presetBusy[key] = true
  try {
    const result = await useLocalPack(pack)
    toast.success(t('embedding.profileSaved', { name: result.profile.name }))
  } catch (err) {
    toast.error(err)
  } finally {
    presetBusy[key] = false
  }
}

async function onTestLocalPack(pack: LocalPackInfo): Promise<void> {
  const key = `local:${pack.id}`
  if (testBusy[key]) return
  testBusy[key] = true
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
    testResults[key] = text
    toast.success(text)
  } catch (err) {
    toast.error(err)
  } finally {
    testBusy[key] = false
  }
}

// ---------- 精排 ----------

function defaultRerankTemplate(): RerankTemplate {
  return {
    schemaVersion: 1,
    id: `custom-rerank-${Date.now().toString(36)}`,
    name: t('embedding.rerankCustomDefaultName'),
    model: 'example-vl-reranker',
    deploymentRevision: 'custom-v1',
    defaults: {
      instruction: "Retrieve images relevant to the user's query.",
      maxSide: 512,
      format: 'jpeg',
      quality: 80,
    },
    request: {
      url: 'https://example.com/v1/rerank',
      headers: [
        { name: 'Authorization', value: 'Bearer {api_key}' },
        { name: 'Content-Type', value: 'application/json' },
      ],
      body:
        '{"model":"{model}","query":"{query}","documents":[{documents}],"instruction":"{instruction}"}',
      documentTemplate: '{"image":"{image_data_url}"}',
    },
    response: {
      listPath: 'results',
      scorePath: 'relevance_score',
      indexPath: 'index',
      order: 'index',
      scoreTransform: 'none',
    },
  }
}

async function useRerankPreset(preset: RerankPreset): Promise<void> {
  const key = `rerank-preset:${preset.id}`
  if (rerankPresetBusy[key]) return
  rerankPresetBusy[key] = true
  try {
    const result = await saveRerankProfile({
      name: preset.name,
      config: rerankConfigFromTemplate(preset),
    })
    if (!rerankProfileId.value) {
      await setSettingValueLocal('rerankProfileId', result.profile.id)
    }
    toast.success(t('embedding.rerankProfileSaved', { name: preset.name }))
  } catch (err) {
    toast.error(err)
  } finally {
    rerankPresetBusy[key] = false
  }
}

async function setSettingValueLocal(key: 'rerankProfileId' | 'rerankMode', value: string): Promise<void> {
  if (key === 'rerankProfileId') rerankProfileId.value = value
  else rerankMode.value = value as 'off' | 'manual' | 'auto'
}

async function onSaveRerankKey(profile: RerankProfile): Promise<void> {
  const key = (rerankKeyInputs[profile.id] ?? '').trim()
  if (!key || rerankKeyBusy[profile.id]) return
  rerankKeyBusy[profile.id] = true
  try {
    const persisted = await setRerankApiKey(profile.id, key)
    rerankKeyInputs[profile.id] = ''
    if (persisted) toast.success(t('embedding.keySaved'))
    else notifySessionOnlyKey()
  } catch (err) {
    toast.error(err)
  } finally {
    rerankKeyBusy[profile.id] = false
  }
}

async function onClearRerankKey(profile: RerankProfile): Promise<void> {
  if (rerankKeyBusy[profile.id]) return
  rerankKeyBusy[profile.id] = true
  try {
    await clearRerankApiKey(profile.id)
    toast.success(t('embedding.keyCleared'))
  } catch (err) {
    toast.error(err)
  } finally {
    rerankKeyBusy[profile.id] = false
  }
}

async function onTestRerankProfile(profile: RerankProfile): Promise<void> {
  if (rerankTestBusy[profile.id]) return
  rerankTestBusy[profile.id] = true
  try {
    const result = await testRerankProfile({
      id: profile.id,
      name: profile.name,
      config: profile.config,
    })
    const text = t('embedding.rerankTestOk', { count: result.count, ms: result.ms })
    rerankTestResults[profile.id] = text
    toast.success(text)
  } catch (err) {
    toast.error(err)
  } finally {
    rerankTestBusy[profile.id] = false
  }
}

async function onDeleteRerankProfile(profile: RerankProfile): Promise<void> {
  try {
    await ElMessageBox.confirm(
      t('embedding.rerankDeleteHint', { name: profile.name }),
      t('embedding.deleteRerankProfile'),
      {
        confirmButtonText: t('common.delete'),
        cancelButtonText: t('common.cancel'),
        confirmButtonClass: 'el-button--danger',
        type: 'warning',
      },
    )
  } catch {
    return
  }
  try {
    await deleteRerankProfile(profile.id)
    toast.success(t('embedding.rerankProfileDeleted', { name: profile.name }))
  } catch (err) {
    toast.error(err)
  }
}

const rerankEditorOpen = ref(false)
const rerankEditorSaving = ref(false)
const rerankEditorTesting = ref(false)
const rerankEditorError = ref('')

interface RerankEditorForm {
  id: string | null
  name: string
  model: string
  deploymentRevision: string
  instruction: string
  maxSide: number
  quality: number
  format: string
  url: string
  headersText: string
  body: string
  documentTemplate: string
  listPath: string
  scorePath: string
  indexPath: string
  order: string
  scoreTransform: string
  apiKey: string
}

const rerankEditor = reactive<RerankEditorForm>({
  id: null,
  name: '',
  model: '',
  deploymentRevision: '',
  instruction: '',
  maxSide: 512,
  quality: 80,
  format: 'jpeg',
  url: '',
  headersText: '',
  body: '',
  documentTemplate: '',
  listPath: '',
  scorePath: '',
  indexPath: '',
  order: 'index',
  scoreTransform: 'none',
  apiKey: '',
})

function openRerankEditor(profile?: RerankProfile): void {
  rerankEditorError.value = ''
  const template = profile
    ? (JSON.parse(JSON.stringify(profile.config.template)) as RerankTemplate)
    : defaultRerankTemplate()
  const config = profile ? profile.config : rerankConfigFromTemplate(template)
  rerankEditor.id = profile?.id ?? null
  rerankEditor.name = profile?.name ?? t('embedding.rerankCustomDefaultName')
  rerankEditor.model = config.model
  rerankEditor.deploymentRevision = config.deploymentRevision
  rerankEditor.instruction = config.instruction
  rerankEditor.maxSide = config.maxSide
  rerankEditor.quality = config.quality
  rerankEditor.format = config.format
  rerankEditor.url = template.request.url
  rerankEditor.headersText = headersToText(template.request.headers)
  rerankEditor.body = template.request.body
  rerankEditor.documentTemplate = template.request.documentTemplate
  rerankEditor.listPath = template.response.listPath
  rerankEditor.scorePath = template.response.scorePath
  rerankEditor.indexPath = template.response.indexPath
  rerankEditor.order = template.response.order
  rerankEditor.scoreTransform = template.response.scoreTransform
  rerankEditor.apiKey = ''
  rerankEditorOpen.value = true
}

function buildRerankConfigFromEditor(): RerankProfileConfig {
  if (!rerankEditor.name.trim()) throw new Error('nameRequired')
  if (!rerankEditor.model.trim()) throw new Error('modelRequired')
  if (!rerankEditor.deploymentRevision.trim()) throw new Error('deploymentRevisionRequired')
  const headers = parseHeaders(rerankEditor.headersText)
  const baseTemplate = rerankEditor.id
    ? (rerankProfileList.value.find((item) => item.id === rerankEditor.id)?.config.template ??
      defaultRerankTemplate())
    : defaultRerankTemplate()
  const template: RerankTemplate = {
    ...baseTemplate,
    id: baseTemplate.id || `custom-rerank-${Date.now().toString(36)}`,
    name: rerankEditor.name.trim(),
    model: rerankEditor.model.trim(),
    deploymentRevision: rerankEditor.deploymentRevision.trim(),
    defaults: {
      instruction: rerankEditor.instruction,
      maxSide: rerankEditor.maxSide,
      format: rerankEditor.format,
      quality: rerankEditor.quality,
    },
    request: {
      url: rerankEditor.url.trim(),
      headers,
      body: rerankEditor.body,
      documentTemplate: rerankEditor.documentTemplate,
    },
    response: {
      listPath: rerankEditor.listPath,
      scorePath: rerankEditor.scorePath,
      indexPath: rerankEditor.indexPath,
      order: rerankEditor.order,
      scoreTransform: rerankEditor.scoreTransform,
    },
  }
  return {
    template,
    model: rerankEditor.model.trim(),
    deploymentRevision: rerankEditor.deploymentRevision.trim(),
    instruction: rerankEditor.instruction,
    maxSide: rerankEditor.maxSide,
    format: rerankEditor.format,
    quality: rerankEditor.quality,
  }
}

async function testRerankEditor(): Promise<void> {
  rerankEditorError.value = ''
  let config: RerankProfileConfig
  try {
    config = buildRerankConfigFromEditor()
  } catch (err) {
    rerankEditorError.value = String((err as Error)?.message ?? err)
    return
  }
  rerankEditorTesting.value = true
  try {
    const result = await testRerankProfile(
      { id: rerankEditor.id, name: rerankEditor.name.trim() || 'test', config },
      rerankEditor.apiKey || undefined,
    )
    toast.success(t('embedding.rerankTestOk', { count: result.count, ms: result.ms }))
  } catch (err) {
    toast.error(err)
  } finally {
    rerankEditorTesting.value = false
  }
}

async function saveRerankEditor(): Promise<void> {
  rerankEditorError.value = ''
  let config: RerankProfileConfig
  try {
    config = buildRerankConfigFromEditor()
  } catch (err) {
    rerankEditorError.value = String((err as Error)?.message ?? err)
    return
  }
  rerankEditorSaving.value = true
  try {
    const saved = await saveRerankProfile({
      id: rerankEditor.id,
      name: rerankEditor.name.trim(),
      config,
    })
    if (rerankEditor.apiKey) {
      const persisted = await setRerankApiKey(saved.profile.id, rerankEditor.apiKey)
      if (!persisted) notifySessionOnlyKey()
    }
    if (!rerankProfileId.value) {
      await setSettingValueLocal('rerankProfileId', saved.profile.id)
    }
    toast.success(t('embedding.rerankProfileSaved', { name: saved.profile.name }))
    rerankEditorOpen.value = false
  } catch (err) {
    rerankEditorError.value = ''
    toast.error(err)
  } finally {
    rerankEditorSaving.value = false
  }
}

function rerankCapKey(profileId: string, scope: string): string {
  return `${profileId}:${scope}`
}

function defaultRerankCap(): number {
  return Math.min(50, Math.max(1, rerankTopK.value || 30))
}

function rerankCapFor(profile: RerankProfile, scope: string): number {
  const key = rerankCapKey(profile.id, scope)
  if (rerankCaps[key] != null) return rerankCaps[key]
  return findGrant(profile, 'rerank', scope)?.maxItems ?? defaultRerankCap()
}

function setRerankCap(profile: RerankProfile, scope: string, value: number | undefined): void {
  const cap = Math.min(50, Math.max(1, Math.round(Number(value) || defaultRerankCap())))
  rerankCaps[rerankCapKey(profile.id, scope)] = cap
}

async function toggleRerankGrant(
  profile: RerankProfile,
  scope: string,
  allow: boolean,
  rootId: number,
): Promise<void> {
  const key = rerankCapKey(profile.id, scope)
  if (rerankGrantBusy[key]) return
  const cap = Math.min(50, Math.max(1, rerankCapFor(profile, scope)))
  const root = library.roots.find((item) => item.id === rootId)
  const rootName = root ? rootDisplayName(root) : t('embedding.thisFolder')
  const origin = rerankOriginLabel(profile)
  try {
    if (allow) {
      await ElMessageBox.confirm(
        t('embedding.grantRerankConfirm', { origin, name: rootName, count: cap }),
        t('embedding.privacy'),
        {
          confirmButtonText: t('embedding.allow'),
          cancelButtonText: t('common.cancel'),
          type: 'warning',
        },
      )
    }
    rerankGrantBusy[key] = true
    await setGrant(profile, 'rerank', scope, allow, cap)
    rerankCaps[key] = cap
  } catch (err) {
    if (err === 'cancel' || err === 'close') return
    toast.error(err)
    await refreshAll().catch(() => {})
  } finally {
    rerankGrantBusy[key] = false
  }
}

async function toggleAutoAddGrant(
  profile: EmbeddingProfile,
  scope: string,
  allow: boolean,
  rootId: number,
): Promise<void> {
  const origin = originLabel(profile)
  try {
    if (allow) {
      const root = library.roots.find((item) => item.id === rootId)
      const rootName = root ? rootDisplayName(root) : t('embedding.thisFolder')
      await ElMessageBox.confirm(
        t('embedding.grantAutoAddConfirm', { origin, name: rootName }),
        t('embedding.privacy'),
        {
          confirmButtonText: t('embedding.allow'),
          cancelButtonText: t('common.cancel'),
          type: 'warning',
        },
      )
    }
    await setGrant(profile, 'auto-add', scope, allow)
  } catch (err) {
    if (err === 'cancel' || err === 'close') return
    toast.error(err)
    await refreshAll().catch(() => {})
  }
}

// ---------- 编辑器 ----------

interface EditorForm {
  id: string | null
  kind: 'remote' | 'local'
  localConfig: EmbeddingProfileConfig | null
  name: string
  source: string
  presetId: string | null
  template: EmbeddingTemplate | null
  model: string
  deploymentRevision: string
  dim: number
  maxSide: number
  quality: number
  format: string
  queryInstruction: string
  docInstruction: string
  url: string
  headersText: string
  imageBody: string
  textBody: string
  embeddingPath: string
  apiKey: string
}

function originLabel(profile: EmbeddingProfile): string {
  if (isLocalProfile(profile)) {
    const pack = localPackForProfile(profile)
    return pack?.displayName ?? profile.config.localPack?.displayName ?? t('embedding.local')
  }
  try {
    return new URL(profile.config.template.request.url).origin
  } catch {
    return profile.config.template.request.url
  }
}

function rerankOriginLabel(profile: RerankProfile): string {
  try {
    return new URL(profile.config.template.request.url).origin
  } catch {
    return profile.config.template.request.url
  }
}

function rerankEffectiveCap(profile: RerankProfile): number {
  const grants = profileGrants(profile.id).filter(
    (grant) => grant.revision === profile.revision && grant.purpose === 'rerank',
  )
  if (!grants.length) return rerankTopK.value
  return Math.min(
    rerankTopK.value,
    ...grants.map((grant) => grant.maxItems ?? rerankTopK.value),
  )
}

const semanticChainText = computed(() => {
  const profile = activeProfile.value
  if (!profile) return ''
  const local = isLocalProfile(profile)
  const rerank = activeRerankProfile.value
  const rerankActive = rerankMode.value !== 'off' && rerank !== null
  if (!rerankActive) {
    return local
      ? t('embedding.chainLocalOnly')
      : t('embedding.chainRemoteOnly', { origin: originLabel(profile) })
  }
  const cap = rerankEffectiveCap(rerank!)
  const origin = rerankOriginLabel(rerank!)
  return local
    ? t('embedding.chainLocalRerank', { origin, count: cap })
    : t('embedding.chainRemoteRerank', {
        embeddingOrigin: originLabel(profile),
        origin,
        count: cap,
      })
})

const rerankModeDesc = computed(() => {
  if (rerankMode.value === 'off') return t('embedding.rerankModeDescOff')
  const profile = activeRerankProfile.value
  if (!profile) return t('embedding.rerankModeDescMissingProfile')
  if (!profile.hasApiKey) return t('embedding.rerankModeDescMissingKey')
  return t(
    rerankMode.value === 'auto'
      ? 'embedding.rerankModeDescAuto'
      : 'embedding.rerankModeDescManual',
    { origin: rerankOriginLabel(profile), count: rerankEffectiveCap(profile) },
  )
})

function localPackStatusText(profile: EmbeddingProfile): string {
  const pack = localPackForProfile(profile)
  if (!pack) return t('embedding.localPackMissing')
  return pack.installed
    ? t('embedding.localPackInstalledShort', { name: pack.displayName })
    : t('embedding.localPackNotInstalledShort', { name: pack.displayName })
}

function packProgressPercent(pack: LocalPackInfo): number {
  return pack.total > 0 ? Math.min(100, Math.floor((pack.downloaded * 100) / pack.total)) : 0
}

const editorOpen = ref(false)
const editorSaving = ref(false)
const editorTesting = ref(false)
const editorError = ref('')
const editor = reactive<EditorForm>({
  id: null,
  kind: 'remote',
  localConfig: null,
  name: '',
  source: 'custom',
  presetId: null,
  template: null,
  model: '',
  deploymentRevision: '',
  dim: 2048,
  maxSide: 768,
  quality: 85,
  format: 'jpeg',
  queryInstruction: '',
  docInstruction: '',
  url: '',
  headersText: '',
  imageBody: '',
  textBody: '',
  embeddingPath: '',
  apiKey: '',
})

function headersToText(headers: HeaderTemplate[]): string {
  return JSON.stringify(headers, null, 2)
}

function parseHeaders(text: string): HeaderTemplate[] {
  const parsed = JSON.parse(text) as unknown
  if (!Array.isArray(parsed)) throw new Error('headers must be an array')
  return parsed.map((item) => {
    const header = item as Partial<HeaderTemplate>
    if (typeof header.name !== 'string' || typeof header.value !== 'string') {
      throw new Error('invalid header')
    }
    return { name: header.name, value: header.value }
  })
}

function openEditor(profile?: EmbeddingProfile): void {
  editorError.value = ''
  const template = profile ? copyTemplate(profile.config.template) : defaultTemplate()
  const config = profile ? profile.config : configFromTemplate(template, 'custom', null)
  const local = isLocalProfile(profile)
  editor.id = profile?.id ?? null
  editor.kind = local ? 'local' : 'remote'
  editor.localConfig = local && profile
    ? (JSON.parse(JSON.stringify(profile.config)) as EmbeddingProfileConfig)
    : null
  editor.name = profile?.name ?? t('embedding.customDefaultName')
  editor.source = config.source
  editor.presetId = config.presetId ?? null
  editor.template = template
  editor.model = config.model
  editor.deploymentRevision = config.deploymentRevision
  editor.dim = config.dim
  editor.maxSide = config.maxSide
  editor.quality = config.quality
  editor.format = config.format
  editor.queryInstruction = config.queryInstruction
  editor.docInstruction = config.docInstruction
  editor.url = template.request.url
  editor.headersText = headersToText(template.request.headers)
  editor.imageBody = template.request.imageBody
  editor.textBody = template.request.textBody
  editor.embeddingPath = template.response.embeddingPath
  editor.apiKey = ''
  editorOpen.value = true
}

function buildConfigFromEditor(): EmbeddingProfileConfig {
  if (!editor.name.trim()) throw new Error('nameRequired')
  if (editor.kind === 'local') {
    if (!editor.localConfig?.localPack) throw new Error('localPackRequired')
    return {
      ...editor.localConfig,
      kind: 'local',
      source: 'local',
      queryInstruction: editor.queryInstruction,
      docInstruction: editor.docInstruction,
    }
  }
  const base = editor.template ? copyTemplate(editor.template) : defaultTemplate()
  const id = base.id || `custom-${Date.now().toString(36)}`
  if (!editor.model.trim()) throw new Error('modelRequired')
  if (!editor.deploymentRevision.trim()) throw new Error('deploymentRevisionRequired')
  const headers = parseHeaders(editor.headersText)
  const template: EmbeddingTemplate = {
    ...base,
    id,
    name: editor.name.trim(),
    model: editor.model.trim(),
    deploymentRevision: editor.deploymentRevision.trim(),
    defaults: {
      dim: editor.dim,
      queryInstruction: editor.queryInstruction,
      docInstruction: editor.docInstruction,
      maxSide: editor.maxSide,
      format: editor.format,
      quality: editor.quality,
    },
    request: {
      url: editor.url.trim(),
      headers,
      imageBody: editor.imageBody,
      textBody: editor.textBody,
    },
    response: { embeddingPath: editor.embeddingPath },
  }
  return {
    kind: 'remote',
    source: editor.source || 'custom',
    presetId: editor.presetId,
    template,
    model: editor.model.trim(),
    deploymentRevision: editor.deploymentRevision.trim(),
    dim: editor.dim,
    queryInstruction: editor.queryInstruction,
    docInstruction: editor.docInstruction,
    maxSide: editor.maxSide,
    format: editor.format,
    quality: editor.quality,
    minSimilarity: null,
    localPack: null,
  }
}

async function testEditor(): Promise<void> {
  editorError.value = ''
  let config: EmbeddingProfileConfig
  try {
    config = buildConfigFromEditor()
  } catch (err) {
    editorError.value = String((err as Error)?.message ?? err)
    return
  }
  editorTesting.value = true
  try {
    const result = await testProfile(
      { id: editor.id, name: editor.name.trim() || 'test', config },
      editor.apiKey || undefined,
    )
    toast.success(
      t('embedding.testOk', { dim: result.dim, image: result.imageMs, text: result.textMs }),
    )
  } catch (err) {
    toast.error(err)
  } finally {
    editorTesting.value = false
  }
}

async function saveEditor(): Promise<void> {
  editorError.value = ''
  let config: EmbeddingProfileConfig
  try {
    config = buildConfigFromEditor()
  } catch (err) {
    editorError.value = String((err as Error)?.message ?? err)
    return
  }
  editorSaving.value = true
  try {
    const saved = await saveProfile({
      id: editor.id,
      name: editor.name.trim(),
      config,
    })
    if (editor.apiKey && editor.kind === 'remote') {
      const persisted = await setApiKey(saved.profile.id, editor.apiKey)
      if (!persisted) notifySessionOnlyKey()
    }
    if (!embeddingProfileId.value) await setActiveProfile(saved.profile.id)
    if (saved.needsRebuild) {
      toast.info(t('embedding.savedNeedsRebuild'))
    } else {
      toast.success(t('embedding.profileSaved', { name: saved.profile.name }))
    }
    editorOpen.value = false
  } catch (err) {
    editorError.value = ''
    toast.error(err)
  } finally {
    editorSaving.value = false
  }
}

// ---------- 配置档与 API Key ----------

async function onSaveKey(profile: EmbeddingProfile): Promise<void> {
  const key = (privateKeyInputs[profile.id] ?? '').trim()
  if (!key || keyBusy[profile.id]) return
  keyBusy[profile.id] = true
  try {
    const persisted = await setApiKey(profile.id, key)
    privateKeyInputs[profile.id] = ''
    if (persisted) toast.success(t('embedding.keySaved'))
    else notifySessionOnlyKey()
  } catch (err) {
    toast.error(err)
  } finally {
    keyBusy[profile.id] = false
  }
}

async function onClearKey(profile: EmbeddingProfile): Promise<void> {
  if (keyBusy[profile.id]) return
  keyBusy[profile.id] = true
  try {
    await clearApiKey(profile.id)
    toast.success(t('embedding.keyCleared'))
  } catch (err) {
    toast.error(err)
  } finally {
    keyBusy[profile.id] = false
  }
}

async function onTestProfile(profile: EmbeddingProfile): Promise<void> {
  if (testBusy[profile.id]) return
  testBusy[profile.id] = true
  try {
    const result = await testProfile({ id: profile.id, name: profile.name, config: profile.config })
    const text = t('embedding.testOk', {
      dim: result.dim,
      image: result.imageMs,
      text: result.textMs,
    })
    testResults[profile.id] = text
    toast.success(text)
  } catch (err) {
    toast.error(err)
  } finally {
    testBusy[profile.id] = false
  }
}

async function onDeleteProfile(profile: EmbeddingProfile): Promise<void> {
  try {
    await ElMessageBox.confirm(
      t('embedding.deleteHint', { name: profile.name }),
      t('embedding.deleteProfile'),
      {
        confirmButtonText: t('common.delete'),
        cancelButtonText: t('common.cancel'),
        confirmButtonClass: 'el-button--danger',
        type: 'warning',
      },
    )
  } catch {
    return
  }
  try {
    await deleteProfile(profile.id)
    if (embeddingProfileId.value === profile.id) {
      embeddingProfileId.value = ''
    }
    toast.success(t('embedding.profileDeleted', { name: profile.name }))
  } catch (err) {
    toast.error(err)
  }
}

// ---------- 授权 ----------

async function toggleGrant(
  profile: EmbeddingProfile,
  purpose: 'query' | 'build',
  scope: string,
  allow: boolean,
  rootId?: number,
): Promise<void> {
  const origin = originLabel(profile)
  try {
    if (allow) {
      const grantRoot = rootId == null
        ? root.value
        : library.roots.find((item) => item.id === rootId)
      const stat = statByScope(scope)
      const rootName = grantRoot ? rootDisplayName(grantRoot) : t('embedding.thisFolder')
      const message =
        purpose === 'query'
          ? t('embedding.grantQueryConfirm', { origin })
          : t('embedding.grantBuildConfirm', {
              origin,
              name: rootName,
              count: stat?.pending ?? 0,
              total: stat?.total ?? grantRoot?.imageCount ?? 0,
            })
      await ElMessageBox.confirm(message, t('embedding.privacy'), {
        confirmButtonText: t('embedding.allow'),
        cancelButtonText: t('common.cancel'),
        type: 'warning',
      })
    }
    await setGrant(profile, purpose, scope, allow)
  } catch (err) {
    if (err === 'cancel' || err === 'close') return
    toast.error(err)
    await refreshAll().catch(() => {})
  }
}

// ---------- 任务与清理 ----------

async function startJob(mode: 'embed' | 'embed-retry' | 'embed-rebuild'): Promise<void> {
  const r = root.value
  const profile = activeProfile.value
  if (!r?.available || !profile) return
  if (mode === 'embed-rebuild') {
    try {
      await ElMessageBox.confirm(
        t('embedding.rebuildHint', {
          name: rootDisplayName(r),
          count: coverage.value?.total ?? r.imageCount,
          origin: originLabel(profile),
        }),
        t('embedding.rebuild'),
        {
          confirmButtonText: t('embedding.rebuild'),
          cancelButtonText: t('common.cancel'),
          type: 'warning',
        },
      )
    } catch {
      return
    }
  }
  if (!enqueueEmbed(r.id, mode, profile)) {
    toast.info(t('embedding.jobAlreadyQueued'))
  }
}

async function clearSpace(imageKey: string, count: number): Promise<void> {
  const r = root.value
  if (!r) return
  try {
    await ElMessageBox.confirm(
      t('embedding.clearHint', { name: rootDisplayName(r), count }),
      t('embedding.clearSpace'),
      {
        confirmButtonText: t('embedding.clearSpace'),
        cancelButtonText: t('common.cancel'),
        confirmButtonClass: 'el-button--danger',
        type: 'warning',
      },
    )
  } catch {
    return
  }
  if (!enqueueEmbed(r.id, 'embed-clear', activeProfile.value, imageKey)) {
    toast.info(t('embedding.jobAlreadyQueued'))
  }
}

function shortKey(key: string): string {
  return key.length > 16 ? `${key.slice(0, 8)}…${key.slice(-4)}` : key
}
</script>

<template>
  <div class="settings-section embedding-page">
    <SettingPageHeader
      :title="t('settings.pages.embedding')"
      :keys="['embeddingEnabled', 'embeddingAutoAfterUpdate', 'rerankProfileId', 'rerankMode']"
    />

    <SettingCard>
      <SettingRow :label="t('embedding.enabled')" :desc="t('embedding.enabledDesc')" setting-key="embeddingEnabled">
        <el-switch v-model="embeddingEnabled" :aria-label="t('embedding.enabled')" />
      </SettingRow>
      <SettingRow
        :label="t('embedding.activeProfile')"
        :desc="t('embedding.activeProfileHint')"
        setting-key="embeddingProfileId"
      >
        <el-select
          v-model="embeddingProfileId"
          style="width: 260px"
          :aria-label="t('embedding.activeProfile')"
          :placeholder="t('embedding.noProfile')"
          :disabled="!profiles.length"
        >
          <el-option
            v-for="profile in profiles"
            :key="profile.id"
            :label="profile.name"
            :value="profile.id"
          />
        </el-select>
      </SettingRow>
      <SettingRow
        :label="t('embedding.autoAfterUpdate')"
        :desc="t('embedding.autoAfterUpdateHint')"
        setting-key="embeddingAutoAfterUpdate"
      >
        <el-switch
          v-model="embeddingAutoAfterUpdate"
          :aria-label="t('embedding.autoAfterUpdate')"
        />
      </SettingRow>
      <div v-if="!embeddingReady" class="embedding-hint">{{ t('embedding.notConfigured') }}</div>
      <div v-else class="embedding-active-meta">
        <span>{{ activeProfile?.config.model }}</span>
        <span>{{ t('embedding.revisionShort', { revision: activeProfile?.revision }) }}</span>
        <span>{{ t('embedding.dimShort', { dim: activeProfile?.config.dim }) }}</span>
      </div>
    </SettingCard>

    <SettingCard :title="t('embedding.profiles')">
      <div v-if="localPacks.length" class="embedding-local-packs">
        <div class="embedding-old-title">{{ t('embedding.localPacks') }}</div>
        <div v-for="pack in localPacks" :key="pack.id" class="embedding-preset">
          <div class="embedding-preset-head">
            <strong>{{ pack.displayName }}</strong>
            <span class="embedding-tag" :class="{ warn: !pack.verifiedAt }">
              {{ pack.verifiedAt ? t('embedding.verified') : t('embedding.unverified') }}
            </span>
          </div>
          <div class="settings-desc">
            {{ pack.id }} · {{ pack.version }} · {{ t('embedding.dimShort', { dim: pack.dim }) }} ·
            {{ formatBytes(pack.total) }}
            <template v-if="pack.license"> · {{ pack.license.name }}</template>
            · {{ t('embedding.local') }}
          </div>
          <div v-if="pack.docsUrl" class="settings-desc">{{ pack.docsUrl }}</div>
          <div
            v-if="pack.downloading || (localModelBusy[pack.id] && !pack.installed)"
            class="embedding-download"
          >
            <el-progress :percentage="packProgressPercent(pack)" />
            <el-button
              v-if="pack.downloading"
              size="small"
              @click="onCancelLocalDownload()"
            >
              {{ t('common.cancel') }}
            </el-button>
            <span v-else class="settings-desc">{{ t('embedding.localPreparing') }}</span>
          </div>
          <div class="embedding-preset-actions">
            <template v-if="pack.installed">
              <span class="embedding-key-state ok">{{ t('embedding.installed') }}</span>
              <el-button
                size="small"
                :loading="testBusy[`local:${pack.id}`]"
                @click="onTestLocalPack(pack)"
              >
                {{ t('embedding.test') }}
              </el-button>
              <el-button
                size="small"
                type="primary"
                :loading="presetBusy[`local:${pack.id}`]"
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
          <div v-if="testResults[`local:${pack.id}`]" class="embedding-test-ok">
            {{ testResults[`local:${pack.id}`] }}
          </div>
        </div>
      </div>
      <div class="embedding-presets">
        <div class="embedding-old-title">{{ t('embedding.remotePresets') }}</div>
        <div v-for="preset in presets" :key="preset.id" class="embedding-preset">
          <div class="embedding-preset-head">
            <strong>{{ preset.name }}</strong>
            <span class="embedding-tag" :class="{ warn: !preset.verified }">
              {{ preset.verified ? t('embedding.verified') : t('embedding.unverified') }}
            </span>
          </div>
          <div class="settings-desc">
            {{ preset.model }} · {{ t('embedding.supportsImage') }} · {{ t('embedding.remote') }}
          </div>
          <div class="embedding-preset-actions">
            <el-button
              size="small"
              type="primary"
              :loading="presetBusy[preset.id]"
              @click="usePreset(preset)"
            >
              {{ t('embedding.usePreset') }}
            </el-button>
            <span v-if="preset.docsUrl" class="settings-desc">{{ preset.docsUrl }}</span>
          </div>
        </div>
        <el-button @click="openEditor()">
          <Plus :size="14" />&nbsp;{{ t('embedding.newCustom') }}
        </el-button>
      </div>

      <div v-if="profiles.length" class="embedding-profile-list">
        <div v-for="profile in profiles" :key="profile.id" class="embedding-profile">
          <div class="embedding-profile-head">
            <div>
              <strong>{{ profile.name }}</strong>
              <span v-if="profile.id === embeddingProfileId" class="embedding-tag current">{{ t('embedding.current') }}</span>
              <div class="settings-desc">
                {{ profile.kind === 'remote' ? t('embedding.remote') : t('embedding.local') }} ·
                {{ profile.config.model }} · {{ originLabel(profile) }} ·
                {{ t('embedding.revisionShort', { revision: profile.revision }) }}
              </div>
            </div>
            <div class="embedding-profile-actions">
              <el-button
                size="small"
                :loading="testBusy[profile.id]"
                :disabled="isLocalProfile(profile) ? !localPackInstalled(profile) : !profile.hasApiKey"
                @click="onTestProfile(profile)"
              >
                {{ t('embedding.test') }}
              </el-button>
              <el-button size="small" @click="openEditor(profile)">{{ t('embedding.edit') }}</el-button>
              <el-button
                size="small"
                :disabled="profile.id === embeddingProfileId"
                @click="setActiveProfile(profile.id).catch(toast.error)"
              >
                {{ t('embedding.setCurrent') }}
              </el-button>
              <el-button size="small" type="danger" text @click="onDeleteProfile(profile)">
                {{ t('common.delete') }}
              </el-button>
            </div>
          </div>
          <div v-if="profile.id === embeddingProfileId" class="embedding-profile-coverage">
            <span v-if="embedding.stats && embedding.stats.profileId === profile.id">
              {{ t('embedding.coverageSummary', {
                usable: embedding.stats.roots.reduce((sum, item) => sum + item.usable, 0),
                total: embedding.stats.roots.reduce((sum, item) => sum + item.total, 0),
                old: embedding.stats.roots.reduce((sum, item) => sum + item.oldSpaces.length, 0),
              }) }}
            </span>
          </div>
          <div v-if="isLocalProfile(profile)" class="settings-desc">
            {{ localPackStatusText(profile) }}
          </div>
          <div v-if="!isLocalProfile(profile)" class="embedding-key-row">
            <span class="embedding-key-state" :class="{ ok: profile.hasApiKey }">
              <KeyRound :size="13" />
              {{ profile.hasApiKey ? t('embedding.keySavedState') : t('embedding.keyMissingState') }}
            </span>
            <el-input
              v-model="privateKeyInputs[profile.id]"
              type="password"
              show-password
              size="small"
              class="embedding-key-input"
              :placeholder="t('embedding.keyPlaceholder')"
              :aria-label="t('embedding.apiKey')"
              @keydown.enter.prevent="onSaveKey(profile)"
            />
            <el-button
              size="small"
              type="primary"
              :disabled="!(privateKeyInputs[profile.id] ?? '').trim()"
              :loading="keyBusy[profile.id]"
              @click="onSaveKey(profile)"
            >
              {{ t('embedding.saveKey') }}
            </el-button>
            <el-button
              v-if="profile.hasApiKey"
              size="small"
              :disabled="keyBusy[profile.id]"
              @click="onClearKey(profile)"
            >
              {{ t('embedding.clearKey') }}
            </el-button>
          </div>
          <div v-if="!isLocalProfile(profile)" class="settings-desc">{{ t('embedding.keyHint') }}</div>
          <div v-if="testResults[profile.id]" class="embedding-test-ok">{{ testResults[profile.id] }}</div>
        </div>
      </div>
      <div v-else class="settings-desc embedding-empty">{{ t('embedding.noProfiles') }}</div>
      <div v-if="embedding.error" class="embedding-error">{{ t('embedding.loadFailed') }}: {{ embedding.error }}</div>
    </SettingCard>

    <SettingCard v-if="activeProfile && !isLocalProfile(activeProfile)" :title="t('embedding.privacy')">
      <div class="settings-desc">{{ t('embedding.privacyIntro', { origin: activeOrigin }) }}</div>
      <SettingRow :label="t('embedding.grantQuery')" :desc="t('embedding.grantQueryHint')">
        <el-switch
          :model-value="hasGrant(activeProfile, 'query', '')"
          :aria-label="t('embedding.grantQuery')"
          @change="(value: string | number | boolean) => toggleGrant(activeProfile!, 'query', '', Boolean(value))"
        />
      </SettingRow>
      <div class="embedding-grants">
        <div v-for="r in library.roots" :key="r.id" class="embedding-grant-row">
          <div>
            <strong>{{ rootDisplayName(r) }}</strong>
            <span class="settings-desc"> · {{ r.available ? t('embedding.rootOnline') : t('embedding.rootOffline') }}</span>
          </div>
          <div class="embedding-grant-actions">
            <template v-if="rootStatFor(r.id)">
              <span class="settings-desc">
                {{ t('embedding.rootBuildGrantLabel') }}
              </span>
              <el-switch
                :model-value="hasGrant(activeProfile, 'build', rootStatFor(r.id)!.scope)"
                :aria-label="t('embedding.grantBuild')"
                @change="(value: string | number | boolean) => toggleGrant(activeProfile!, 'build', rootStatFor(r.id)!.scope, Boolean(value), r.id)"
              />
              <span class="settings-desc">
                {{ t('embedding.rootAutoAddGrantLabel') }}
              </span>
              <el-switch
                :model-value="hasGrant(activeProfile, 'auto-add', rootStatFor(r.id)!.scope)"
                :aria-label="t('embedding.grantAutoAdd')"
                @change="(value: string | number | boolean) => toggleAutoAddGrant(activeProfile!, rootStatFor(r.id)!.scope, Boolean(value), r.id)"
              />
            </template>
          </div>
        </div>
      </div>
      <div class="settings-desc">{{ t('embedding.revokeHint') }}</div>
    </SettingCard>

    <SettingCard :title="t('embedding.library')">
      <SettingRow :label="t('embedding.folder')">
        <el-select v-model="selected" style="width: 230px" :aria-label="t('embedding.folder')">
          <el-option
            v-for="r in library.roots"
            :key="r.id"
            :value="r.id"
            :label="rootDisplayName(r)"
            :disabled="!r.available"
            :title="r.path"
          />
        </el-select>
      </SettingRow>
      <div v-if="root?.available && rootStat" class="embedding-stats">
        <template v-if="coverage">
          <div class="embedding-summary">
            <strong>{{ t('embedding.usableSummary', { usable: coverage.usable, total: coverage.total }) }}</strong>
            <span>
              {{ t('embedding.detailSummary', {
                pending: coverage.pending,
                failed: coverage.failed,
                refresh: coverage.refreshFailed,
              }) }}
            </span>
          </div>
          <el-progress :percentage="progressPercent" :show-text="false" :stroke-width="5" />
          <div class="embedding-actions">
            <el-button
              type="primary"
              :disabled="!readyForBuild || busy || !hasWork"
              @click="startJob(coverage.pending > 0 ? 'embed' : 'embed-retry')"
            >
              <Sparkles :size="15" />&nbsp;
              {{
                coverage.pending > 0
                  ? coverage.usable > 0
                    ? t('embedding.continueBuild')
                    : t('embedding.startBuild')
                  : coverage.failed > 0 || coverage.refreshFailed > 0
                    ? t('embedding.retryFailed')
                    : t('embedding.allUsable')
              }}
            </el-button>
            <el-button
              v-if="coverage.pending > 0 && (coverage.failed > 0 || coverage.refreshFailed > 0)"
              :disabled="!readyForBuild || busy"
              @click="startJob('embed-retry')"
            >
              {{ t('embedding.retryFailed') }}
            </el-button>
            <el-button :disabled="!readyForBuild || busy || coverage.total === 0" @click="startJob('embed-rebuild')">
              {{ t('embedding.rebuild') }}
            </el-button>
            <el-button
              type="danger"
              text
              :disabled="busy || coverage.usable === 0"
              @click="clearSpace(activeProfile?.imageKey ?? '', coverage.usable)"
            >
              {{ t('embedding.clearSpace') }}
            </el-button>
          </div>
          <div class="settings-desc">{{ t(buildHintKey) }}</div>
        </template>
        <template v-else>
          <div class="settings-desc">
            {{ t(activeProfile ? 'embedding.selectStatsHint' : 'embedding.noActiveStatsHint') }}
          </div>
        </template>

        <div v-if="rootStat.oldSpaces.length" class="embedding-old-spaces">
          <div class="embedding-old-title">{{ t('embedding.oldSpaces') }}</div>
          <div v-for="space in rootStat.oldSpaces" :key="space.imageKey" class="embedding-old-row">
            <div>
              <code :title="space.imageKey">{{ shortKey(space.imageKey) }}</code>
              <span class="settings-desc">
                · {{ t('embedding.spaceMeta', { count: space.count, dim: space.dim, codec: space.codec }) }}
              </span>
            </div>
            <el-button size="small" type="danger" text @click="clearSpace(space.imageKey, space.count)">
              {{ t('embedding.clearSpace') }}
            </el-button>
          </div>
          <div class="settings-desc">{{ t('embedding.oldSpacesHint') }}</div>
        </div>
        <div v-else-if="rootStat.oldSpaces.length === 0" class="settings-desc embedding-empty">
          {{ t('embedding.noSpaces') }}
        </div>
      </div>
      <div v-else-if="root && !root.available" class="settings-desc">{{ t('embedding.rootOffline') }}</div>
      <div v-else class="settings-desc">{{ t('embedding.noRoot') }}</div>
    </SettingCard>

    <SettingCard v-if="semanticChainText" :title="t('embedding.chain')">
      <div class="settings-desc">{{ semanticChainText }}</div>
      <template v-if="activeRerankProfile">
        <div v-if="rerankMode !== 'off'" class="settings-desc">
          {{
            t('embedding.rerankPrivacyNote', {
              origin: rerankOriginLabel(activeRerankProfile),
              count: rerankEffectiveCap(activeRerankProfile),
            })
          }}
        </div>
        <div class="embedding-grants">
          <div v-for="r in library.roots" :key="r.id" class="embedding-grant-row">
            <div>
              <strong>{{ rootDisplayName(r) }}</strong>
              <span class="settings-desc">
                · {{ t('embedding.rerankGrantOrigin', { origin: rerankOriginLabel(activeRerankProfile) }) }}
              </span>
            </div>
            <div v-if="rootStatFor(r.id)" class="embedding-grant-actions">
              <span class="settings-desc">{{ t('embedding.rerankGrantLabel') }}</span>
              <el-switch
                :model-value="!!findGrant(activeRerankProfile, 'rerank', rootStatFor(r.id)!.scope)"
                :aria-label="t('embedding.grantRerank')"
                :loading="rerankGrantBusy[rerankCapKey(activeRerankProfile.id, rootStatFor(r.id)!.scope)]"
                @change="(value: string | number | boolean) => toggleRerankGrant(activeRerankProfile!, rootStatFor(r.id)!.scope, Boolean(value), r.id)"
              />
              <el-input-number
                size="small"
                :min="1"
                :max="50"
                :precision="0"
                :model-value="rerankCapFor(activeRerankProfile, rootStatFor(r.id)!.scope)"
                :aria-label="t('embedding.rerankGrantMaxLabel')"
                @update:model-value="(value: number | undefined) => setRerankCap(activeRerankProfile!, rootStatFor(r.id)!.scope, value)"
              />
              <el-button
                v-if="findGrant(activeRerankProfile, 'rerank', rootStatFor(r.id)!.scope) && findGrant(activeRerankProfile, 'rerank', rootStatFor(r.id)!.scope)!.maxItems !== rerankCapFor(activeRerankProfile, rootStatFor(r.id)!.scope)"
                size="small"
                :loading="rerankGrantBusy[rerankCapKey(activeRerankProfile.id, rootStatFor(r.id)!.scope)]"
                @click="toggleRerankGrant(activeRerankProfile!, rootStatFor(r.id)!.scope, true, r.id)"
              >
                {{ t('embedding.applyRerankCap') }}
              </el-button>
            </div>
          </div>
        </div>
        <div class="settings-desc">{{ t('embedding.rerankRevokeHint') }}</div>
      </template>
    </SettingCard>

    <SettingCard :title="t('embedding.rerankSection')">
      <SettingRow :label="t('embedding.rerankModeLabel')" :desc="rerankModeDesc" setting-key="rerankMode">
        <el-select v-model="rerankMode" style="width: 200px" :aria-label="t('embedding.rerankModeLabel')">
          <el-option :label="t('embedding.rerankOff')" value="off" />
          <el-option :label="t('embedding.rerankManual')" value="manual" />
          <el-option :label="t('embedding.rerankAuto')" value="auto" />
        </el-select>
      </SettingRow>
      <SettingRow
        :label="t('embedding.rerankProfile')"
        :desc="t('embedding.rerankProfileHint')"
        setting-key="rerankProfileId"
      >
        <el-select
          v-model="rerankProfileId"
          style="width: 260px"
          :disabled="!rerankProfileList.length"
          :placeholder="t('embedding.rerankNone')"
          :aria-label="t('embedding.rerankProfile')"
        >
          <el-option :label="t('embedding.rerankNone')" value="" />
          <el-option
            v-for="profile in rerankProfileList"
            :key="profile.id"
            :label="profile.name"
            :value="profile.id"
          />
        </el-select>
      </SettingRow>
      <div class="settings-desc">{{ t('embedding.rerankDevHint') }}</div>

      <div v-if="rerankPresetList.length" class="embedding-presets">
        <div class="embedding-old-title">{{ t('embedding.rerankPresets') }}</div>
        <div v-for="preset in rerankPresetList" :key="preset.id" class="embedding-preset">
          <div class="embedding-preset-head">
            <strong>{{ preset.name }}</strong>
            <span class="embedding-tag" :class="{ warn: !preset.verified }">
              {{ preset.verified ? t('embedding.verified') : t('embedding.unverified') }}
            </span>
          </div>
          <div class="settings-desc">
            {{ preset.model }} · {{ t('embedding.remote') }} · {{ t('embedding.rerankLabel') }}
          </div>
          <div v-if="preset.docsUrl" class="settings-desc">{{ preset.docsUrl }}</div>
          <div class="embedding-preset-actions">
            <el-button
              size="small"
              type="primary"
              :loading="rerankPresetBusy[`rerank-preset:${preset.id}`]"
              @click="useRerankPreset(preset)"
            >
              {{ t('embedding.usePreset') }}
            </el-button>
          </div>
        </div>
      </div>
      <div class="embedding-presets">
        <el-button @click="openRerankEditor()">
          <Plus :size="14" />&nbsp;{{ t('embedding.newCustomRerank') }}
        </el-button>
      </div>

      <div v-if="rerankProfileList.length" class="embedding-profile-list">
        <div v-for="profile in rerankProfileList" :key="profile.id" class="embedding-profile">
          <div class="embedding-profile-head">
            <div>
              <strong>{{ profile.name }}</strong>
              <span v-if="profile.id === rerankProfileId" class="embedding-tag current">
                {{ t('embedding.current') }}
              </span>
              <div class="settings-desc">
                {{ profile.config.model }} · {{ rerankOriginLabel(profile) }} ·
                {{ t('embedding.revisionShort', { revision: profile.revision }) }}
              </div>
            </div>
            <div class="embedding-profile-actions">
              <el-button
                size="small"
                :loading="rerankTestBusy[profile.id]"
                :disabled="!profile.hasApiKey"
                @click="onTestRerankProfile(profile)"
              >
                {{ t('embedding.test') }}
              </el-button>
              <el-button size="small" @click="openRerankEditor(profile)">
                {{ t('embedding.edit') }}
              </el-button>
              <el-button
                size="small"
                :disabled="profile.id === rerankProfileId"
                @click="rerankProfileId = profile.id"
              >
                {{ t('embedding.setCurrent') }}
              </el-button>
              <el-button size="small" type="danger" text @click="onDeleteRerankProfile(profile)">
                {{ t('common.delete') }}
              </el-button>
            </div>
          </div>
          <div class="embedding-key-row">
            <span class="embedding-key-state" :class="{ ok: profile.hasApiKey }">
              <KeyRound :size="13" />
              {{ profile.hasApiKey ? t('embedding.keySavedState') : t('embedding.keyMissingState') }}
            </span>
            <el-input
              v-model="rerankKeyInputs[profile.id]"
              type="password"
              show-password
              size="small"
              class="embedding-key-input"
              :placeholder="t('embedding.keyPlaceholder')"
              :aria-label="t('embedding.apiKey')"
              @keydown.enter.prevent="onSaveRerankKey(profile)"
            />
            <el-button
              size="small"
              type="primary"
              :disabled="!(rerankKeyInputs[profile.id] ?? '').trim()"
              :loading="rerankKeyBusy[profile.id]"
              @click="onSaveRerankKey(profile)"
            >
              {{ t('embedding.saveKey') }}
            </el-button>
            <el-button
              v-if="profile.hasApiKey"
              size="small"
              :disabled="rerankKeyBusy[profile.id]"
              @click="onClearRerankKey(profile)"
            >
              {{ t('embedding.clearKey') }}
            </el-button>
          </div>
          <div class="settings-desc">{{ t('embedding.keyHint') }}</div>
          <div v-if="rerankTestResults[profile.id]" class="embedding-test-ok">
            {{ rerankTestResults[profile.id] }}
          </div>
        </div>
      </div>
      <div v-else class="settings-desc embedding-empty">{{ t('embedding.noRerankProfiles') }}</div>
    </SettingCard>

    <SettingCard :title="t('embedding.notes')">
      <ul class="embedding-notes">
        <li>{{ t('embedding.noteRemote') }}</li>
        <li>{{ t('embedding.noteCache') }}</li>
        <li>{{ t('embedding.noteKey') }}</li>
        <li>{{ t('embedding.noteNoSecret') }}</li>
      </ul>
    </SettingCard>

    <el-dialog
      v-model="editorOpen"
      :title="editor.id ? t('embedding.editProfile') : t('embedding.newCustom')"
      width="min(760px, calc(100vw - 48px))"
      top="6vh"
      append-to-body
    >
      <div class="embedding-editor">
        <el-form label-position="top" @submit.prevent>
          <el-form-item :label="t('embedding.name')">
            <el-input v-model="editor.name" :aria-label="t('embedding.name')" />
          </el-form-item>
          <div v-if="editor.kind === 'local'" class="settings-desc">
            {{ t('embedding.localEditorHint', { name: editor.localConfig?.localPack?.displayName ?? '' }) }}
          </div>
          <div v-if="editor.kind === 'remote'" class="embedding-form-grid">
            <el-form-item :label="t('embedding.model')">
              <el-input v-model="editor.model" />
            </el-form-item>
            <el-form-item :label="t('embedding.deploymentRevision')">
              <el-input v-model="editor.deploymentRevision" />
            </el-form-item>
            <el-form-item :label="t('embedding.dimension')">
              <el-input-number v-model="editor.dim" :min="1" :max="8192" :precision="0" />
            </el-form-item>
            <el-form-item :label="t('embedding.maxSide')">
              <el-input-number v-model="editor.maxSide" :min="224" :max="2048" :precision="0" />
            </el-form-item>
            <el-form-item :label="t('embedding.quality')">
              <el-input-number v-model="editor.quality" :min="60" :max="95" :precision="0" />
            </el-form-item>
            <el-form-item :label="t('embedding.format')">
              <el-select v-model="editor.format">
                <el-option label="JPEG" value="jpeg" />
                <el-option label="PNG" value="png" />
                <el-option label="WebP" value="webp" />
              </el-select>
            </el-form-item>
          </div>
          <template v-if="editor.kind === 'remote'">
            <el-form-item :label="t('embedding.url')">
              <el-input v-model="editor.url" />
            </el-form-item>
            <el-form-item :label="t('embedding.headers')">
              <el-input v-model="editor.headersText" type="textarea" :rows="4" />
            </el-form-item>
            <el-form-item :label="t('embedding.imageBody')">
              <el-input v-model="editor.imageBody" type="textarea" :rows="3" />
            </el-form-item>
            <el-form-item :label="t('embedding.textBody')">
              <el-input v-model="editor.textBody" type="textarea" :rows="3" />
            </el-form-item>
            <el-form-item :label="t('embedding.embeddingPath')">
              <el-input v-model="editor.embeddingPath" />
            </el-form-item>
          </template>
          <div class="embedding-form-grid">
            <el-form-item :label="t('embedding.queryInstruction')">
              <el-input v-model="editor.queryInstruction" />
            </el-form-item>
            <el-form-item v-if="editor.kind === 'remote'" :label="t('embedding.docInstruction')">
              <el-input v-model="editor.docInstruction" />
            </el-form-item>
          </div>
          <el-form-item v-if="editor.kind === 'remote'" :label="t('embedding.apiKey')">
            <el-input
              v-model="editor.apiKey"
              type="password"
              show-password
              :placeholder="t('embedding.keyPlaceholder')"
            />
          </el-form-item>
        </el-form>
        <div class="settings-desc">{{ t('embedding.editorHint') }}</div>
        <div v-if="editorError" class="embedding-error">{{ t(`errors.invalidEmbeddingTemplate`) }}: {{ editorError }}</div>
      </div>
      <template #footer>
        <el-button @click="editorOpen = false">{{ t('common.cancel') }}</el-button>
        <el-button :loading="editorTesting" @click="testEditor">{{ t('embedding.test') }}</el-button>
        <el-button type="primary" :loading="editorSaving" @click="saveEditor">
          {{ t('embedding.validateAndSave') }}
        </el-button>
      </template>
    </el-dialog>

    <el-dialog
      v-model="rerankEditorOpen"
      :title="rerankEditor.id ? t('embedding.editRerankProfile') : t('embedding.newCustomRerank')"
      width="min(820px, calc(100vw - 48px))"
      top="6vh"
      append-to-body
    >
      <div class="embedding-editor">
        <el-form label-position="top" @submit.prevent>
          <el-form-item :label="t('embedding.name')">
            <el-input v-model="rerankEditor.name" :aria-label="t('embedding.name')" />
          </el-form-item>
          <div class="embedding-form-grid">
            <el-form-item :label="t('embedding.model')">
              <el-input v-model="rerankEditor.model" />
            </el-form-item>
            <el-form-item :label="t('embedding.deploymentRevision')">
              <el-input v-model="rerankEditor.deploymentRevision" />
            </el-form-item>
            <el-form-item :label="t('embedding.maxSide')">
              <el-input-number v-model="rerankEditor.maxSide" :min="224" :max="2048" :precision="0" />
            </el-form-item>
            <el-form-item :label="t('embedding.quality')">
              <el-input-number v-model="rerankEditor.quality" :min="60" :max="95" :precision="0" />
            </el-form-item>
            <el-form-item :label="t('embedding.format')">
              <el-select v-model="rerankEditor.format">
                <el-option label="JPEG" value="jpeg" />
                <el-option label="PNG" value="png" />
                <el-option label="WebP" value="webp" />
              </el-select>
            </el-form-item>
          </div>
          <el-form-item :label="t('embedding.rerankInstruction')">
            <el-input v-model="rerankEditor.instruction" />
          </el-form-item>
          <el-form-item :label="t('embedding.url')">
            <el-input v-model="rerankEditor.url" />
          </el-form-item>
          <el-form-item :label="t('embedding.headers')">
            <el-input v-model="rerankEditor.headersText" type="textarea" :rows="4" />
          </el-form-item>
          <el-form-item :label="t('embedding.rerankBody')">
            <el-input v-model="rerankEditor.body" type="textarea" :rows="3" />
          </el-form-item>
          <el-form-item :label="t('embedding.rerankDocumentTemplate')">
            <el-input v-model="rerankEditor.documentTemplate" type="textarea" :rows="2" />
          </el-form-item>
          <div class="embedding-form-grid">
            <el-form-item :label="t('embedding.rerankListPath')">
              <el-input v-model="rerankEditor.listPath" />
            </el-form-item>
            <el-form-item :label="t('embedding.rerankScorePath')">
              <el-input v-model="rerankEditor.scorePath" />
            </el-form-item>
            <el-form-item :label="t('embedding.rerankIndexPath')">
              <el-input v-model="rerankEditor.indexPath" />
            </el-form-item>
            <el-form-item :label="t('embedding.rerankOrder')">
              <el-select v-model="rerankEditor.order">
                <el-option :label="t('embedding.rerankOrderIndex')" value="index" />
                <el-option :label="t('embedding.rerankOrderInput')" value="input" />
              </el-select>
            </el-form-item>
            <el-form-item :label="t('embedding.rerankScoreTransform')">
              <el-select v-model="rerankEditor.scoreTransform">
                <el-option :label="t('embedding.rerankTransformNone')" value="none" />
                <el-option :label="t('embedding.rerankTransformSigmoid')" value="sigmoid" />
              </el-select>
            </el-form-item>
          </div>
          <el-form-item :label="t('embedding.apiKey')">
            <el-input
              v-model="rerankEditor.apiKey"
              type="password"
              show-password
              :placeholder="t('embedding.keyPlaceholder')"
            />
          </el-form-item>
        </el-form>
        <div class="settings-desc">{{ t('embedding.rerankEditorHint') }}</div>
        <div v-if="rerankEditorError" class="embedding-error">
          {{ t(`errors.invalidEmbeddingTemplate`) }}: {{ rerankEditorError }}
        </div>
      </div>
      <template #footer>
        <el-button @click="rerankEditorOpen = false">{{ t('common.cancel') }}</el-button>
        <el-button :loading="rerankEditorTesting" @click="testRerankEditor">
          {{ t('embedding.test') }}
        </el-button>
        <el-button type="primary" :loading="rerankEditorSaving" @click="saveRerankEditor">
          {{ t('embedding.validateAndSave') }}
        </el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.embedding-hint {
  padding: var(--s2) 0;
  color: var(--text-2);
  font-size: 13px;
}
.embedding-active-meta {
  display: flex;
  flex-wrap: wrap;
  gap: var(--s3);
  padding: var(--s2) 0;
  color: var(--text-2);
  font-size: 12px;
}
.embedding-presets,
.embedding-local-packs {
  display: grid;
  gap: var(--s3);
  padding-bottom: var(--s3);
}
.embedding-download {
  display: flex;
  align-items: center;
  gap: var(--s2);
  margin-top: var(--s2);
}
.embedding-download .el-progress {
  width: 220px;
}
.embedding-download .el-button {
  margin: 0;
}
.embedding-preset,
.embedding-profile {
  padding: var(--s3);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--bg-2);
}
.embedding-preset-head,
.embedding-profile-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: var(--s2);
  flex-wrap: wrap;
}
.embedding-preset-actions,
.embedding-profile-actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--s2);
  margin-top: var(--s2);
}
.embedding-profile-actions .el-button,
.embedding-preset-actions .el-button {
  margin: 0;
}
.embedding-tag {
  display: inline-block;
  margin-left: var(--s2);
  padding: 1px 6px;
  border-radius: 4px;
  font-size: 11px;
  color: var(--accent);
  background: color-mix(in srgb, var(--accent) 14%, transparent);
}
.embedding-tag.warn {
  color: var(--warning, #c07a00);
  background: color-mix(in srgb, var(--warning, #c07a00) 14%, transparent);
}
.embedding-profile-list {
  display: grid;
  gap: var(--s3);
  padding: var(--s3) 0;
}
.embedding-profile-coverage {
  margin-top: var(--s2);
  color: var(--text-2);
  font-size: 12px;
}
.embedding-key-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--s2);
  margin-top: var(--s2);
}
.embedding-key-state {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  color: var(--text-2);
  font-size: 12px;
}
.embedding-key-state.ok {
  color: var(--accent);
}
.embedding-key-input {
  width: 210px;
}
.embedding-key-row .el-button {
  margin: 0;
}
.embedding-test-ok {
  margin-top: var(--s2);
  color: var(--accent);
  font-size: 12px;
}
.embedding-empty {
  padding: var(--s2) 0;
}
.embedding-error {
  margin-top: var(--s2);
  color: var(--el-color-danger);
  font-size: 12px;
}
.embedding-grants {
  display: grid;
  gap: var(--s2);
  padding: var(--s2) 0;
}
.embedding-grant-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--s2);
  flex-wrap: wrap;
}
.embedding-grant-actions {
  display: flex;
  align-items: center;
  gap: var(--s2);
}
.embedding-stats {
  padding: var(--s3) 0;
}
.embedding-summary,
.embedding-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--s2);
}
.embedding-summary {
  justify-content: space-between;
  margin-bottom: var(--s2);
  font-size: 13px;
}
.embedding-summary span {
  color: var(--text-2);
}
.embedding-actions {
  margin: var(--s3) 0 var(--s2);
}
.embedding-actions .el-button {
  margin: 0;
}
.embedding-old-spaces {
  margin-top: var(--s3);
  padding-top: var(--s3);
  border-top: 1px solid var(--border);
}
.embedding-old-title {
  margin-bottom: var(--s2);
  font-size: 13px;
  font-weight: 600;
}
.embedding-old-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--s2);
  padding: 4px 0;
  font-size: 12px;
}
.embedding-notes {
  margin: 0;
  padding-left: 18px;
  color: var(--text-2);
  font-size: 12px;
  line-height: 1.8;
}
.embedding-editor {
  max-height: 64vh;
  overflow-y: auto;
  padding-right: var(--s2);
}
.embedding-form-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0 var(--s3);
}
</style>
