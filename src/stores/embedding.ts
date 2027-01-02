import { computed, reactive } from 'vue'

import * as api from '../api/backend'
import type {
  EmbeddingCatalog,
  EmbeddingJobTarget,
  EmbeddingModelProgress,
  EmbeddingProfile,
  EmbeddingProfileConfig,
  EmbeddingProfileInput,
  EmbeddingPurpose,
  EmbeddingStats,
  EmbeddingTestResult,
  EmbeddingTemplate,
  GrantInfo,
  LocalPackInfo,
  LocalPackManifest,
  ProfileVerification,
  QualityVerificationArtifact,
  RerankProfile,
  RerankProfileConfig,
  RerankProfileInput,
  RerankTemplate,
  RerankTestResult,
  SaveProfileResult,
  SaveRerankProfileResult,
  SemanticCoverage,
  JobDone,
} from '../api/types'
import { t } from '../i18n'
import { enqueue, onJobDone } from './job'
import {
  disableSemanticSearch,
  markSemanticStale,
  refreshSemanticSearch,
  updateSemanticCoverage,
} from './library'
import { setSettingValue, useSetting } from './settings'
import { toast } from './toast'
import { recommendedMinSimilarity } from '../utils/minSimilarity'

interface EmbeddingState {
  catalog: EmbeddingCatalog | null
  stats: EmbeddingStats | null
  statsLoading: boolean
  error: string
}

export const embedding = reactive<EmbeddingState>({
  catalog: null,
  stats: null,
  statsLoading: false,
  error: '',
})

function afterEnabledChanged(value: boolean): void {
  if (!value) {
    disableSemanticSearch()
    return
  }
  void refreshStats().catch(() => {})
  refreshSemanticSearch()
}

function afterProfileChanged(): void {
  void refreshStats().catch(() => {})
  refreshSemanticSearch()
}

export const embeddingEnabled = useSetting('embeddingEnabled', {
  onSaved: (value) => afterEnabledChanged(value),
})
export const embeddingAutoAfterUpdate = useSetting('embeddingAutoAfterUpdate')
export const embeddingProfileId = useSetting('embeddingProfileId', {
  onSaved: () => afterProfileChanged(),
})
export const rerankEnabled = useSetting('rerankEnabled')
export const rerankProfileId = useSetting('rerankProfileId')
export const rerankMode = useSetting('rerankMode')
export const rerankTopK = useSetting('rerankTopK')

export const activeProfile = computed<EmbeddingProfile | null>(() => {
  const id = embeddingProfileId.value
  if (!id) return null
  return embedding.catalog?.profiles.find((profile) => profile.id === id) ?? null
})

export function isLocalProfile(profile: EmbeddingProfile | null | undefined): boolean {
  return !!profile && (profile.kind === 'local' || profile.config.kind === 'local')
}

export function verificationFor(profileId: string): ProfileVerification | null {
  return embedding.catalog?.verifications?.find((item) => item.profileId === profileId) ?? null
}

export const activeVerification = computed<ProfileVerification | null>(() => {
  const profile = activeProfile.value
  return profile ? verificationFor(profile.id) : null
})

export function recommendedThresholdFor(profile: EmbeddingProfile | null | undefined): number {
  if (!profile) return recommendedMinSimilarity(undefined)
  const verification = verificationFor(profile.id)
  if (verification && Number.isFinite(verification.recommendedMinSimilarity)) {
    return recommendedMinSimilarity(verification.recommendedMinSimilarity)
  }
  const template = profile.config.template
  return recommendedMinSimilarity(
    template.thresholdCalibration?.recommended ?? verification?.thresholdCalibration?.recommended,
  )
}

/** True when the profile keeps a custom threshold that differs from the model recommendation. */
export function thresholdNeedsRecalibration(
  profile: EmbeddingProfile | null | undefined,
): boolean {
  if (!profile) return false
  const value = profile.config.minSimilarity
  if (value == null) return false
  return Math.abs(value - recommendedThresholdFor(profile)) >= 1e-6
}

export function localPackForProfile(
  profile: EmbeddingProfile | null | undefined,
): LocalPackInfo | null {
  if (!profile || !isLocalProfile(profile)) return null
  const pack = profile.config.localPack
  if (!pack) return null
  return (
    embedding.catalog?.localPacks.find(
      (item) => item.id === pack.id && item.version === pack.version,
    ) ?? null
  )
}

export function localPackInstalled(profile: EmbeddingProfile | null | undefined): boolean {
  const pack = localPackForProfile(profile)
  return !!pack?.installed
}

export const embeddingReady = computed(() => {
  if (!embeddingEnabled.value) return false
  const profile = activeProfile.value
  if (!profile) return false
  if (isLocalProfile(profile)) return localPackInstalled(profile)
  return true
})

export const localModelBusy = reactive<Record<string, boolean>>({})

export function localConfigFromPack(pack: LocalPackInfo): EmbeddingProfileConfig {
  const raw = JSON.parse(JSON.stringify(pack)) as Record<string, unknown>
  delete raw.installed
  delete raw.downloading
  delete raw.downloaded
  delete raw.total
  const localPack = raw as unknown as LocalPackManifest
  const template: EmbeddingTemplate = {
    schemaVersion: 1,
    id: localPack.id,
    name: localPack.displayName,
    modalities: [...localPack.modalities],
    model: localPack.id,
    deploymentRevision: localPack.version,
    defaults: {
      dim: localPack.dim,
      queryInstruction: '',
      docInstruction: '',
      maxSide: Math.min(2048, Math.max(224, localPack.preprocess.cropSize)),
      format: 'jpeg',
      quality: 85,
    },
    request: {
      url: '',
      headers: [],
      imageBody: '',
      textBody: '',
    },
    response: { embeddingPath: '' },
    docsUrl: localPack.docsUrl ?? null,
    verifiedAt: localPack.verifiedAt ?? null,
    endpointVerifiedAt: localPack.endpointVerifiedAt ?? null,
    qualityVerifiedAt: localPack.qualityVerifiedAt ?? null,
    verificationSummary: localPack.verificationSummary ?? null,
    thresholdCalibration: localPack.thresholdCalibration ?? null,
  }
  return {
    kind: 'local',
    source: 'local',
    presetId: null,
    template,
    model: localPack.id,
    deploymentRevision: localPack.version,
    dim: localPack.dim,
    queryInstruction: '',
    docInstruction: '',
    maxSide: template.defaults.maxSide,
    format: 'jpeg',
    quality: 85,
    minSimilarity: recommendedMinSimilarity(pack.recommendedMinSimilarity),
    localPack,
  }
}

export const rerankProfiles = computed<RerankProfile[]>(
  () => embedding.catalog?.rerankProfiles ?? [],
)

export const activeRerankProfile = computed<RerankProfile | null>(() => {
  const id = rerankProfileId.value
  if (!id) return null
  return rerankProfiles.value.find((profile) => profile.id === id) ?? null
})

export const rerankReady = computed(() => {
  if (!rerankEnabled.value || rerankMode.value === 'off') return false
  const profile = activeRerankProfile.value
  return !!profile && profile.hasApiKey
})

export interface ProfileRef {
  id: string
  revision: number
}

export function profileGrants(profileId: string): GrantInfo[] {
  return (embedding.catalog?.grants ?? []).filter((grant) => grant.profileId === profileId)
}

export function findGrant(
  profile: ProfileRef | null,
  purpose: EmbeddingPurpose,
  rootScope: string,
): GrantInfo | null {
  if (!profile) return null
  return (
    profileGrants(profile.id).find(
      (grant) =>
        grant.revision === profile.revision &&
        grant.purpose === purpose &&
        grant.rootScope === rootScope,
    ) ?? null
  )
}

export function hasGrant(
  profile: ProfileRef | null,
  purpose: EmbeddingPurpose,
  rootScope: string,
): boolean {
  return findGrant(profile, purpose, rootScope) !== null
}

export async function refreshCatalog(): Promise<void> {
  embedding.catalog = await api.listEmbeddingCatalog()
  embedding.error = ''
}

let statsRequestSeq = 0

export async function refreshStats(profileId?: string | null): Promise<void> {
  const targetProfile = profileId ?? (embeddingProfileId.value || null)
  const seq = ++statsRequestSeq
  embedding.statsLoading = true
  try {
    const stats = await api.embeddingStats(targetProfile)
    // Ignore stale or out-of-order responses.
    if (
      seq === statsRequestSeq &&
      (targetProfile ?? '') === (embeddingProfileId.value || '')
    ) {
      embedding.stats = stats
      syncCoverageFromStats(stats)
    }
  } finally {
    if (seq === statsRequestSeq) embedding.statsLoading = false
  }
}

function syncCoverageFromStats(stats: EmbeddingStats): void {
  if (!stats.profileId) return
  const active = activeProfile.value
  if (!active || stats.profileId !== active.id) return
  const coverage: SemanticCoverage = {
    total: 0,
    usable: 0,
    pending: 0,
    failed: 0,
    refreshFailed: 0,
  }
  for (const root of stats.roots) {
    if (!root.available) continue
    coverage.total += root.total
    coverage.usable += root.usable
    coverage.pending += root.pending
    coverage.failed += root.failed
    coverage.refreshFailed += root.refreshFailed
  }
  updateSemanticCoverage(coverage)
}

let refreshAllPromise: Promise<void> | null = null
let refreshAllQueued = false

export function refreshAll(): Promise<void> {
  if (refreshAllPromise) {
    refreshAllQueued = true
    return refreshAllPromise
  }
  const run = async (): Promise<void> => {
    try {
      do {
        refreshAllQueued = false
        await Promise.all([refreshCatalog(), refreshStats()])
        // Sync coverage once catalog (and thus activeProfile) is fresh.
        if (embedding.stats) syncCoverageFromStats(embedding.stats)
      } while (refreshAllQueued)
    } finally {
      refreshAllPromise = null
      if (refreshAllQueued) {
        refreshAllQueued = false
        void refreshAll().catch(() => {})
      }
    }
  }
  refreshAllPromise = run()
  return refreshAllPromise
}

export async function saveProfile(input: EmbeddingProfileInput): Promise<SaveProfileResult> {
  const previous = input.id
    ? (embedding.catalog?.profiles.find((profile) => profile.id === input.id) ?? null)
    : null
  const previousMin = previous?.config.minSimilarity ?? null
  const nextMin = input.config.minSimilarity ?? null
  const thresholdChanged = previous !== null && previousMin !== nextMin
  const result = await api.saveEmbeddingProfile(input)
  await refreshAll()
  if (
    (result.imageKeyChanged || result.textKeyChanged || thresholdChanged) &&
    embeddingProfileId.value === result.profile.id
  ) {
    refreshSemanticSearch()
  }
  return result
}

export async function setActiveMinSimilarity(value: number | null): Promise<void> {
  const profile = activeProfile.value
  if (!profile) return
  if ((profile.config.minSimilarity ?? null) === (value ?? null)) return
  await saveProfile({
    id: profile.id,
    name: profile.name,
    config: { ...profile.config, minSimilarity: value },
  })
}

export async function deleteProfile(id: string): Promise<void> {
  const wasActive = embeddingProfileId.value === id
  await api.deleteEmbeddingProfile(id)
  if (wasActive) {
    await setSettingValue('embeddingEnabled', false)
    await setSettingValue('embeddingProfileId', '')
  }
  await refreshAll()
}

export async function setApiKey(profileId: string, key: string): Promise<boolean> {
  const result = await api.setEmbeddingApiKey(profileId, key)
  await refreshCatalog()
  return result.persisted
}

export async function clearApiKey(profileId: string): Promise<void> {
  await api.clearEmbeddingApiKey(profileId)
  await refreshCatalog()
}

export async function testProfile(
  input: EmbeddingProfileInput,
  apiKey?: string,
): Promise<EmbeddingTestResult> {
  return api.testEmbeddingProfile(input, apiKey)
}

export async function importVerification(
  profileId: string,
  artifact: QualityVerificationArtifact,
): Promise<ProfileVerification> {
  const verification = await api.importEmbeddingVerification(profileId, artifact)
  await refreshAll()
  return verification
}

export async function saveRerankProfile(
  input: RerankProfileInput,
): Promise<SaveRerankProfileResult> {
  const result = await api.saveRerankProfile(input)
  await refreshCatalog()
  return result
}

export async function deleteRerankProfile(id: string): Promise<void> {
  const wasActive = rerankProfileId.value === id
  await api.deleteRerankProfile(id)
  if (wasActive) {
    await setSettingValue('rerankMode', 'off')
    await setSettingValue('rerankProfileId', '')
  }
  await refreshCatalog()
}

export async function setRerankApiKey(profileId: string, key: string): Promise<boolean> {
  const result = await api.setRerankApiKey(profileId, key)
  await refreshCatalog()
  return result.persisted
}

export async function clearRerankApiKey(profileId: string): Promise<void> {
  await api.clearRerankApiKey(profileId)
  await refreshCatalog()
}

export async function testRerankProfile(
  input: RerankProfileInput,
  apiKey?: string,
): Promise<RerankTestResult> {
  return api.testRerankProfile(input, apiKey)
}

export function rerankConfigFromTemplate(template: RerankTemplate): RerankProfileConfig {
  const base = JSON.parse(JSON.stringify(template)) as RerankTemplate
  return {
    template: base,
    model: base.model,
    deploymentRevision: base.deploymentRevision,
    instruction: base.defaults.instruction,
    maxSide: base.defaults.maxSide,
    format: base.defaults.format,
    quality: base.defaults.quality,
  }
}

export async function setGrant(
  profile: ProfileRef,
  purpose: EmbeddingPurpose,
  rootScope: string,
  allow: boolean,
  maxItems?: number | null,
): Promise<void> {
  await api.setEmbeddingGrant(
    profile.id,
    profile.revision,
    purpose,
    rootScope,
    allow,
    maxItems ?? null,
  )
  await refreshCatalog()
}

export async function downloadLocalModel(packId: string): Promise<void> {
  if (localModelBusy[packId]) return
  localModelBusy[packId] = true
  try {
    await api.downloadEmbeddingModel(packId)
  } finally {
    localModelBusy[packId] = false
    await refreshCatalog().catch(() => {})
  }
}

export async function cancelLocalModelDownload(): Promise<void> {
  await api.cancelEmbeddingModelDownload()
}

export async function removeLocalModel(packId: string): Promise<void> {
  if (localModelBusy[packId]) return
  localModelBusy[packId] = true
  try {
    const active = activeProfile.value
    await api.removeEmbeddingModel(packId)
    if (active && isLocalProfile(active) && active.config.localPack?.id === packId) {
      disableSemanticSearch()
    }
    await refreshAll()
  } finally {
    localModelBusy[packId] = false
  }
}

export async function useLocalPack(pack: LocalPackInfo): Promise<SaveProfileResult> {
  const result = await saveProfile({
    name: pack.displayName,
    config: localConfigFromPack(pack),
  })
  if (!embeddingProfileId.value) await setActiveProfile(result.profile.id)
  return result
}

export async function setActiveProfile(id: string): Promise<void> {
  await setSettingValue('embeddingProfileId', id)
}

export function targetFor(profile: EmbeddingProfile, rel?: string | null): EmbeddingJobTarget {
  const target: EmbeddingJobTarget = {
    profileId: profile.id,
    revision: profile.revision,
    imageKey: profile.imageKey,
    trigger: 'manual',
  }
  if (rel) target.rel = rel
  return target
}

export function enqueueEmbed(
  rootId: number,
  mode: 'embed' | 'embed-retry' | 'embed-rebuild' | 'embed-clear',
  profile: EmbeddingProfile | null = activeProfile.value,
  imageKey?: string,
  rel?: string,
): boolean {
  if (mode === 'embed-clear') {
    const key = imageKey ?? profile?.imageKey
    if (!key) return false
    return enqueue(rootId, 'embed-clear', { imageKey: key })
  }
  if (!profile) return false
  return enqueue(rootId, mode, targetFor(profile, rel))
}

let initPromise: Promise<void> | null = null
let unlisteners: (() => void)[] = []
let refreshTimer = 0
let catalogTimer = 0

function scheduleIndexRefresh(): void {
  if (refreshTimer) return
  refreshTimer = window.setTimeout(() => {
    refreshTimer = 0
    void refreshAll()
      .then(() => markSemanticStale())
      .catch((err) => {
        console.error('Failed to refresh embedding index state', err)
      })
  }, 150)
}

function scheduleCatalogRefresh(): void {
  if (catalogTimer) return
  catalogTimer = window.setTimeout(() => {
    catalogTimer = 0
    void refreshAll().catch((err) => {
      console.error('Failed to refresh local embedding models', err)
    })
  }, 100)
}

function applyModelProgress(progress: EmbeddingModelProgress): void {
  const pack = embedding.catalog?.localPacks.find((item) => item.id === progress.packId)
  if (!pack) return
  const terminal = progress.phase === 'done' || progress.phase === 'error'
  pack.downloading = !terminal
  pack.downloaded = progress.downloadedBytes
  pack.total = progress.totalBytes || pack.total
  if (progress.phase === 'done') {
    pack.installed = true
    pack.downloaded = pack.total
  }
}

async function maybeAutoAddAfterUpdate(done: JobDone): Promise<void> {
  if (done.mode !== 'update' || done.error || done.cancelled || !done.scanComplete) return
  if (!embeddingAutoAfterUpdate.value || !embeddingEnabled.value) return
  const profile = activeProfile.value
  if (!profile) return
  if (!done.updateId) {
    if (done.added > 0) toast.info(t('embedding.autoAddManifestMissing'))
    return
  }
  if (isLocalProfile(profile)) {
    if (!localPackInstalled(profile)) {
      toast.info(t('embedding.autoAddLocalMissing'))
      return
    }
  } else if (!profile.hasApiKey) {
    toast.info(t('embedding.autoAddNeedsKey'))
    return
  }
  const stats = await api.embeddingStats(profile.id).catch(() => null)
  const current = activeProfile.value
  if (
    !current ||
    current.id !== profile.id ||
    current.revision !== profile.revision ||
    !embeddingAutoAfterUpdate.value ||
    !embeddingEnabled.value
  ) {
    return
  }
  const root = stats?.roots.find((item) => item.rootId === done.rootId)
  if (!root || !root.available) return
  if (root.usable === 0) {
    toast.info(t('embedding.autoAddNotBuilt'))
    return
  }
  if (!isLocalProfile(current) && !hasGrant(current, 'auto-add', root.scope)) {
    toast.info(t('embedding.autoAddNeedsGrant'))
    return
  }
  const target: EmbeddingJobTarget = {
    profileId: current.id,
    revision: current.revision,
    imageKey: current.imageKey,
    trigger: 'auto',
    updateId: done.updateId,
  }
  if (enqueue(done.rootId, 'embed', target, { background: true })) {
    toast.info(t('embedding.autoAddQueued'))
  }
}

export function initEmbedding(): Promise<void> {
  return (initPromise ??= (async () => {
    await refreshAll()
    const pending: Promise<() => void>[] = [
      api.onEmbeddingIndexChanged(() => {
        scheduleIndexRefresh()
      }),
      api.onEmbeddingModelProgress((progress) => {
        applyModelProgress(progress)
      }),
      api.onEmbeddingModelsChanged(() => {
        scheduleCatalogRefresh()
      }),
    ]
    const offDone = onJobDone(maybeAutoAddAfterUpdate)
    unlisteners.push(offDone)
    for (const promise of pending) {
      const off = await promise
      if (initPromise === null) {
        void off()
        return
      }
      unlisteners.push(off)
    }
  })().catch((err) => {
    initPromise = null
    for (const off of unlisteners) void off()
    unlisteners = []
    throw err
  }))
}

export function disposeEmbedding(): void {
  initPromise = null
  if (refreshTimer) {
    window.clearTimeout(refreshTimer)
    refreshTimer = 0
  }
  if (catalogTimer) {
    window.clearTimeout(catalogTimer)
    catalogTimer = 0
  }
  const offs = unlisteners
  unlisteners = []
  for (const off of offs) void off()
}

export function notifySessionOnlyKey(): void {
  toast.info(t('embedding.keySessionOnly'))
}
