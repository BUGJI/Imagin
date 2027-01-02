<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { ElMessageBox } from 'element-plus'
import {
  ChevronDown,
  Circle,
  CircleCheck,
  SlidersHorizontal,
  Sparkles,
} from 'lucide-vue-next'

import {
  exportEmbeddingFailures,
  listEmbeddingFailures,
} from '../../api/backend'
import type {
  EmbeddingProfile,
  FailureExport,
  FailureList,
  FailureRecord,
  QualityVerificationArtifact,
  RerankProfile,
  RootEmbeddingStats,
  RootInfo,
} from '../../api/types'
import { t } from '../../i18n'
import {
  activeProfile,
  activeRerankProfile,
  activeVerification,
  embedding,
  embeddingAutoAfterUpdate,
  embeddingEnabled,
  embeddingProfileId,
  enqueueEmbed,
  findGrant,
  hasGrant,
  importVerification,
  isLocalProfile,
  localPackForProfile,
  localPackInstalled,
  profileGrants,
  recommendedThresholdFor,
  refreshAll,
  refreshStats,
  rerankEnabled,
  rerankMode,
  rerankProfileId,
  rerankTopK,
  setActiveMinSimilarity,
  setGrant,
  thresholdNeedsRecalibration,
} from '../../stores/embedding'
import { job } from '../../stores/job'
import { library } from '../../stores/library'
import {
  devOptions,
  embeddingConcurrency,
  embeddingVerificationTools,
} from '../../stores/preferences'
import { rootDisplayName } from '../../stores/rootPrefs'
import { useSetting } from '../../stores/settings'
import { errorText, toast } from '../../stores/toast'
import { formatCount } from '../../utils/format'
import EmbeddingManagerDialog from './embedding/EmbeddingManagerDialog.vue'
import MinSimilarityControl from './embedding/MinSimilarityControl.vue'
import { embeddingOriginLabel, rerankOriginLabel } from './embedding/helpers'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'

const busy = computed(() => !!job.running || job.queue.length > 0)
const profiles = computed<EmbeddingProfile[]>(() => embedding.catalog?.profiles ?? [])
const rerankProfileList = computed<RerankProfile[]>(() => embedding.catalog?.rerankProfiles ?? [])

const managerOpen = ref(false)
const managerTab = ref<'embedding' | 'rerank'>('embedding')
const managerStart = ref<'list' | 'add' | 'key'>('list')

function openManager(
  tab: 'embedding' | 'rerank' = 'embedding',
  start: 'list' | 'add' | 'key' = 'list',
): void {
  managerTab.value = tab
  managerStart.value = start
  managerOpen.value = true
}

const setupMode = useSetting('embeddingSetupMode')
const advancedMode = computed(() => setupMode.value === 'advanced')

// 本地模型后端固定限制为最多 4 并发，界面最大值与提示跟随当前配置。
const concurrencyMax = computed(() => (isLocalProfile(activeProfile.value) ? 4 : 8))

const autoAfterUpdateDescText = computed(() => {
  const desc = t('embedding.autoAfterUpdateDesc')
  return embeddingEnabled.value ? desc : `${desc} ${t('embedding.disabledHint')}`
})

const concurrencyDescText = computed(() => {
  const parts = [t('embedding.concurrencyDesc')]
  parts.push(
    isLocalProfile(activeProfile.value)
      ? t('embedding.concurrencyLocalMax')
      : t('embedding.concurrencyRange', { max: concurrencyMax.value }),
  )
  if (!embeddingEnabled.value) parts.push(t('embedding.disabledHint'))
  return parts.join(' ')
})

function setConcurrency(next: number): void {
  const clamped = Math.min(concurrencyMax.value, Math.max(1, Math.round(next)))
  embeddingConcurrency.value = clamped
}

function onConcurrencyInput(value: number | undefined): void {
  if (value == null) return
  const numeric = Number(value)
  if (!Number.isFinite(numeric)) return
  setConcurrency(numeric)
}

watch(concurrencyMax, (max) => {
  if (Number(embeddingConcurrency.value) > max) {
    embeddingConcurrency.value = max
  }
})

const activeMinSimilarity = computed<number | null>(
  () => activeProfile.value?.config.minSimilarity ?? null,
)
const activeRecommended = computed(() => recommendedThresholdFor(activeProfile.value))
const activeThresholdCustom = computed(() => thresholdNeedsRecalibration(activeProfile.value))
const activeVerificationState = computed(() => activeVerification.value?.state ?? 'unverified')
const importingVerification = ref(false)
const verificationOpen = ref(false)

function verificationStateLabel(state: string): string {
  if (state === 'qualityVerified') return t('embedding.verificationQuality')
  if (state === 'endpointVerified') return t('embedding.verificationEndpoint')
  return t('embedding.verificationUnverified')
}

function verificationClass(state: string): string {
  if (state === 'qualityVerified') return 'verified'
  if (state === 'endpointVerified') return 'endpoint'
  return 'unverified'
}

const verificationTimeText = computed(() => {
  const record = activeVerification.value?.quality ?? activeVerification.value?.endpoint
  if (!record?.verifiedAt) return ''
  return new Date(record.verifiedAt).toLocaleString()
})

const verificationSummaryText = computed(() => {
  const record = activeVerification.value?.quality ?? activeVerification.value?.endpoint
  if (!record) return ''
  const summary = record.summary as Record<string, unknown>
  const parts: string[] = []
  if (typeof summary.note === 'string' && summary.note.trim()) parts.push(summary.note.trim())
  if (typeof summary.datasetVersion === 'string') parts.push(`dataset ${summary.datasetVersion}`)
  if (typeof summary.variant === 'string') parts.push(summary.variant)
  if (typeof summary.recommendedMinSimilarity === 'number') {
    parts.push(
      t('embedding.thresholdRecommended', {
        value: Number(summary.recommendedMinSimilarity).toFixed(2),
      }),
    )
  }
  return parts.join(' · ')
})

const activeCalibrationSource = computed<'provisional' | 'evaluated' | ''>(() => {
  const source = activeVerification.value?.thresholdCalibration?.source
  if (source === 'evaluated') return 'evaluated'
  if (source) return 'provisional'
  return ''
})

async function onMinSimilarityChange(value: number | null): Promise<void> {
  if (!activeProfile.value) return
  try {
    await setActiveMinSimilarity(value)
  } catch (err) {
    toast.error(err)
  }
}

async function importVerificationArtifact(): Promise<void> {
  const profile = activeProfile.value
  if (!profile || importingVerification.value) return
  let text: string
  try {
    const result = await ElMessageBox.prompt(
      t('embedding.verificationImportPrompt'),
      t('embedding.verificationImport'),
      {
        inputType: 'textarea',
        confirmButtonText: t('common.confirm'),
        cancelButtonText: t('common.cancel'),
      },
    )
    text = String(result.value ?? '').trim()
  } catch {
    return
  }
  if (!text) return
  let artifact: QualityVerificationArtifact
  try {
    artifact = JSON.parse(text) as QualityVerificationArtifact
  } catch (err) {
    toast.error(
      t('embedding.verificationImportInvalid', {
        detail: err instanceof Error ? err.message : String(err),
      }),
    )
    return
  }
  importingVerification.value = true
  try {
    await importVerification(profile.id, artifact)
    toast.success(t('embedding.verificationImportOk'))
  } catch (err) {
    toast.error(err)
  } finally {
    importingVerification.value = false
  }
}

// 切换当前模型后，如果新模型保留自定义阈值，提示可能需要重新校准。
let lastActiveProfileId = embeddingProfileId.value
watch(
  () => embeddingProfileId.value,
  (id) => {
    const previous = lastActiveProfileId
    lastActiveProfileId = id
    if (!previous || !id || previous === id) return
    if (thresholdNeedsRecalibration(activeProfile.value)) {
      toast.info(t('embedding.thresholdSwitchHint'))
    }
  },
)

// ---------- 失败记录与导出 ----------

const failures = ref<FailureList | null>(null)
const failuresLoading = ref(false)
const failuresError = ref('')
const failuresOpen = ref(false)
const failureBusy = ref<string | null>(null)
const failureExport = ref<FailureExport | null>(null)
const failureKindFilter = ref('')
let failureRequest = 0

function failureKindLabel(kind: string): string {
  switch (kind) {
    case 'network':
      return t('embedding.failureKindNetwork')
    case 'server':
      return t('embedding.failureKindServer')
    case 'auth':
      return t('embedding.failureKindAuth')
    case 'modelLoad':
      return t('embedding.failureKindModelLoad')
    case 'imageDecode':
      return t('embedding.failureKindImageDecode')
    case 'fileChanged':
      return t('embedding.failureKindFileChanged')
    default:
      return t('embedding.failureKindUnknown')
  }
}

const failureKindEntries = computed(() => {
  const list = failures.value
  if (!list) return []
  return Object.entries(list.counts.byKind)
    .map(([kind, count]) => ({ kind, count }))
    .sort((a, b) => b.count - a.count)
})

const filteredFailureItems = computed(() => {
  const items = failures.value?.items ?? []
  return failureKindFilter.value
    ? items.filter((item) => item.errorKind === failureKindFilter.value)
    : items
})

async function loadFailures(): Promise<void> {
  const root = selectedRow.value
  const profile = activeProfile.value
  failureExport.value = null
  failuresError.value = ''
  if (!root || !profile || !root.root.available) {
    failureRequest += 1
    failures.value = null
    failuresLoading.value = false
    failureKindFilter.value = ''
    return
  }
  const request = ++failureRequest
  failuresLoading.value = true
  try {
    const list = await listEmbeddingFailures(root.root.id, profile.id)
    if (request !== failureRequest) return
    failures.value = list
    if (
      failureKindFilter.value &&
      !(failureKindFilter.value in list.counts.byKind)
    ) {
      failureKindFilter.value = ''
    }
  } catch (err) {
    if (request !== failureRequest) return
    failures.value = null
    failuresError.value = errorText(err)
  } finally {
    if (request === failureRequest) failuresLoading.value = false
  }
}

async function exportFailures(): Promise<void> {
  const root = selectedRow.value
  const profile = activeProfile.value
  if (!root || !profile || failureBusy.value) return
  failureBusy.value = 'export'
  try {
    const result = await exportEmbeddingFailures(root.root.id, profile.id)
    failureExport.value = result
    toast.success(t('embedding.failureExportOk'))
  } catch (err) {
    toast.error(err)
  } finally {
    failureBusy.value = null
  }
}

async function copyFailureExport(): Promise<void> {
  const text = failureExport.value?.json
  if (!text) return
  try {
    if (typeof navigator === 'undefined' || !navigator.clipboard?.writeText) {
      throw new Error('clipboardUnavailable')
    }
    await navigator.clipboard.writeText(text)
    toast.success(t('embedding.failureExportCopied'))
  } catch (err) {
    toast.error(err)
  }
}

function retryFailure(item: FailureRecord): void {
  const root = selectedRow.value
  const profile = activeProfile.value
  if (!root || !profile) return
  if (enqueueEmbed(root.root.id, 'embed-retry', profile, undefined, item.rel)) {
    toast.info(
      t(
        item.errorKind === 'fileChanged'
          ? 'embedding.failureReindexQueued'
          : 'embedding.failureRetryQueued',
        { rel: item.rel },
      ),
    )
  } else {
    toast.info(t('embedding.jobAlreadyQueued'))
  }
}

const activeStatsMatch = computed(
  () =>
    !!activeProfile.value &&
    embedding.stats?.profileId === activeProfile.value.id &&
    embedding.stats?.imageKey === activeProfile.value.imageKey,
)
const activeOrigin = computed(() =>
  activeProfile.value ? embeddingOriginLabel(activeProfile.value) : '',
)
const rerankActive = computed(
  () => rerankEnabled.value && rerankMode.value !== 'off' && activeRerankProfile.value !== null,
)
const rerankChoice = computed<'off' | 'manual' | 'auto'>({
  get: () => (rerankEnabled.value && rerankMode.value !== 'off' ? rerankMode.value : 'off'),
  set: (value) => {
    if (value === 'off') {
      rerankEnabled.value = false
      rerankMode.value = 'off'
      return
    }
    rerankEnabled.value = true
    rerankMode.value = value
  },
})

const showEmbeddingPrivacy = computed(
  () => activeProfile.value !== null && !isLocalProfile(activeProfile.value),
)

const coverageTotals = computed(() => {
  if (!activeStatsMatch.value || !embedding.stats) return null
  const totals = { roots: 0, total: 0, usable: 0, pending: 0, failed: 0, refreshFailed: 0 }
  for (const root of embedding.stats.roots) {
    if (!root.available) continue
    totals.roots += 1
    totals.total += root.total
    totals.usable += root.usable
    totals.pending += root.pending
    totals.failed += root.failed
    totals.refreshFailed += root.refreshFailed
  }
  return totals
})

function rootStatFor(rootId: number): RootEmbeddingStats | null {
  return embedding.stats?.roots.find((item) => item.rootId === rootId) ?? null
}

function rootScope(row: LibraryRow): string {
  return row.stat?.scope ?? ''
}

function statByScope(scope: string): RootEmbeddingStats | null {
  return embedding.stats?.roots.find((item) => item.scope === scope) ?? null
}

function coverageFor(rootId: number): RootEmbeddingStats | null {
  return activeStatsMatch.value ? rootStatFor(rootId) : null
}

function readyForBuildFor(rootId: number): boolean {
  const profile = activeProfile.value
  const stat = coverageFor(rootId)
  if (!embeddingEnabled.value || profile === null || stat === null || !stat.available) {
    return false
  }
  if (isLocalProfile(profile)) return localPackInstalled(profile)
  return profile.hasApiKey && hasGrant(profile, 'build', stat.scope)
}

function buildHintFor(rootId: number): string {
  if (!embeddingEnabled.value) return 'embedding.disabledHint'
  const profile = activeProfile.value
  if (!profile) return 'embedding.needProfile'
  if (isLocalProfile(profile)) {
    return localPackInstalled(profile) ? '' : 'embedding.needLocalPack'
  }
  if (!profile.hasApiKey) return 'embedding.needKey'
  const stat = coverageFor(rootId)
  if (!stat || !hasGrant(profile, 'build', stat.scope)) {
    return 'embedding.needBuildGrant'
  }
  return ''
}

function progressPercentFor(stat: RootEmbeddingStats): number {
  if (stat.total === 0) return 0
  return Math.min(100, Math.floor((stat.usable * 100) / stat.total))
}

function hasWorkFor(rootId: number): boolean {
  const stat = coverageFor(rootId)
  if (!stat) return false
  return stat.pending > 0 || stat.failed > 0 || stat.refreshFailed > 0
}

interface RowJobState {
  running: boolean
  queued: boolean
  paused: boolean
  processed: number
  total: number
}

interface LibraryRow {
  root: RootInfo
  stat: RootEmbeddingStats | null
  coverage: RootEmbeddingStats | null
  ready: boolean
  hasWork: boolean
  hintKey: string
  percent: number
  complete: boolean
  job: RowJobState | null
}

function isCompleteCoverage(coverage: RootEmbeddingStats): boolean {
  return (
    coverage.total > 0 &&
    coverage.pending === 0 &&
    coverage.failed === 0 &&
    coverage.refreshFailed === 0 &&
    coverage.usable === coverage.total
  )
}

function rowEmbedJobState(rootId: number): RowJobState | null {
  const running = job.running
  if (
    running &&
    running.rootId === rootId &&
    running.mode.startsWith('embed') &&
    running.mode !== 'embed-clear'
  ) {
    const progress = job.progress && job.progress.rootId === rootId ? job.progress : null
    return {
      running: true,
      queued: false,
      paused: running.paused === true || progress?.paused === true,
      processed: progress?.processed ?? 0,
      total: progress?.total ?? 0,
    }
  }
  if (
    job.queue.some(
      (item) =>
        item.rootId === rootId &&
        item.mode.startsWith('embed') &&
        item.mode !== 'embed-clear',
    )
  ) {
    return { running: false, queued: true, paused: false, processed: 0, total: 0 }
  }
  return null
}

const libraryRows = computed<LibraryRow[]>(() =>
  library.roots.map((root) => {
    const stat = rootStatFor(root.id)
    const coverage = activeStatsMatch.value ? stat : null
    return {
      root,
      stat,
      coverage,
      ready: readyForBuildFor(root.id),
      hasWork: hasWorkFor(root.id),
      hintKey: buildHintFor(root.id),
      percent: coverage ? progressPercentFor(coverage) : 0,
      complete: coverage ? isCompleteCoverage(coverage) : false,
      job: rowEmbedJobState(root.id),
    }
  }),
)

const incompleteRows = computed<LibraryRow[]>(() => {
  const currentRootId = library.activeRootId
  return libraryRows.value
    .filter((row) => !row.complete)
    .sort((a, b) => {
      const aCurrent = a.root.id === currentRootId ? 1 : 0
      const bCurrent = b.root.id === currentRootId ? 1 : 0
      if (aCurrent !== bCurrent) return bCurrent - aCurrent
      return a.percent - b.percent
    })
})

const completedRows = computed<LibraryRow[]>(() =>
  libraryRows.value.filter((row) => row.complete),
)

// 已完成的图库默认折叠到列表末尾，避免挤占有待处理项的视线。
const completedCollapsed = ref(true)

const libraryGroups = computed(() => {
  const groups: {
    key: string
    label: string
    rows: LibraryRow[]
    collapsible: boolean
    collapsed: boolean
  }[] = []
  if (incompleteRows.value.length > 0) {
    groups.push({
      key: 'incomplete',
      label: '',
      rows: incompleteRows.value,
      collapsible: false,
      collapsed: false,
    })
  }
  if (completedRows.value.length > 0) {
    groups.push({
      key: 'completed',
      label: t('embedding.completedGroup', { count: completedRows.value.length }),
      rows: completedCollapsed.value ? [] : completedRows.value,
      collapsible: true,
      collapsed: completedCollapsed.value,
    })
  }
  return groups
})

function toggleCompletedGroup(): void {
  completedCollapsed.value = !completedCollapsed.value
}

const hasCoverageRows = computed(() => libraryRows.value.some((row) => row.coverage !== null))

const unfinishedWorkRows = computed(() =>
  libraryRows.value.filter((row) => row.coverage !== null && row.hasWork),
)

const unfinishedPendingTotal = computed(() =>
  unfinishedWorkRows.value.reduce((sum, row) => sum + (row.coverage?.pending ?? 0), 0),
)

const unfinishedFailedTotal = computed(() =>
  unfinishedWorkRows.value.reduce(
    (sum, row) => sum + (row.coverage?.failed ?? 0) + (row.coverage?.refreshFailed ?? 0),
    0,
  ),
)

const activeEmbedJob = computed<{
  name: string
  paused: boolean
  processed: number
  total: number
} | null>(() => {
  const running = job.running
  if (!running || !running.mode.startsWith('embed') || running.mode === 'embed-clear') return null
  const progress = job.progress && job.progress.rootId === running.rootId ? job.progress : null
  const root = library.roots.find((item) => item.id === running.rootId)
  return {
    name: root ? rootDisplayName(root) : '',
    paused: running.paused === true || progress?.paused === true,
    processed: progress?.processed ?? 0,
    total: progress?.total ?? 0,
  }
})

const activeEmbedJobText = computed(() => {
  const current = activeEmbedJob.value
  if (!current) return ''
  const name = current.name || t('embedding.library')
  const processed = formatCount(current.processed)
  const total = formatCount(current.total)
  if (current.paused) return t('embedding.toolbarPaused', { name, processed, total })
  if (current.total <= 0) return t('embedding.toolbarPreparing', { name })
  return t('embedding.toolbarRunning', { name, processed, total })
})

function rowJobStatusText(state: RowJobState): string {
  if (state.queued) return t('embedding.rowQueued')
  const processed = formatCount(state.processed)
  const total = formatCount(state.total)
  if (state.paused) return t('embedding.rowPaused', { processed, total })
  if (state.total <= 0) return t('embedding.rowPreparing')
  return t('embedding.rowIndexing', { processed, total })
}

const rootGrantSummary = computed(() => {
  const rows = libraryRows.value.filter((row) => row.root.available && row.stat !== null)
  const missing: LibraryRow[] = []
  for (const row of rows) {
    const scope = row.stat?.scope ?? ''
    const missingBuild =
      showEmbeddingPrivacy.value &&
      activeProfile.value !== null &&
      !hasGrant(activeProfile.value, 'build', scope)
    const missingRerank =
      rerankActive.value &&
      activeRerankProfile.value !== null &&
      !findGrant(activeRerankProfile.value, 'rerank', scope)
    if (missingBuild || missingRerank) missing.push(row)
  }
  return { total: rows.length, granted: rows.length - missing.length, missing }
})

const selectedRootId = ref<number | null>(null)
const selectedRow = computed<LibraryRow | null>(
  () => libraryRows.value.find((row) => row.root.id === selectedRootId.value) ?? null,
)
watch(
  () => library.roots,
  (roots) => {
    if (selectedRootId.value === null) return
    if (!roots.some((root) => root.id === selectedRootId.value)) {
      selectedRootId.value = null
    }
  },
  { immediate: true },
)

function toggleRoot(rootId: number): void {
  selectedRootId.value = selectedRootId.value === rootId ? null : rootId
}

// ---------- 总览：配置步骤 ----------

interface SetupStep {
  key: 'enabled' | 'model' | 'credential' | 'grant' | 'index'
  done: boolean
  labelKey: string
  buttonKey: string
  value: string
}

const setupSteps = computed<SetupStep[]>(() => {
  const profile = activeProfile.value
  const local = isLocalProfile(profile)
  const totals = coverageTotals.value
  const indexed =
    totals !== null &&
    totals.usable > 0 &&
    totals.pending === 0 &&
    totals.failed === 0 &&
    totals.refreshFailed === 0
  const localPack = local ? localPackForProfile(profile) : null
  const localCredentialDone = local ? localPackInstalled(profile) : !!profile?.hasApiKey
  const localCredentialValue = !profile
    ? ''
    : localPack
      ? localPack.installed
        ? t('embedding.localInstalledState')
        : t('embedding.localNotInstalledState')
      : t('embedding.localPackMissing')
  const steps: SetupStep[] = [
    {
      key: 'enabled',
      done: embeddingEnabled.value,
      labelKey: 'embedding.stepEnabled',
      buttonKey: 'embedding.nextEnable',
      value: '',
    },
    {
      key: 'model',
      done: profile !== null,
      labelKey: 'embedding.stepModel',
      buttonKey: 'embedding.nextAddModel',
      value: profile?.name ?? t('embedding.noProfile'),
    },
    {
      key: 'credential',
      done: profile !== null && localCredentialDone,
      labelKey: 'embedding.stepCredential',
      buttonKey: local ? 'embedding.nextManageLocal' : 'embedding.nextSaveKey',
      value: local
        ? localCredentialValue
        : profile
          ? profile.hasApiKey
            ? t('embedding.keySavedState')
            : t('embedding.keyMissingState')
          : '',
    },
  ]
  if (!local) {
    steps.push({
      key: 'grant',
      done: profile !== null && hasGrant(profile, 'query', ''),
      labelKey: 'embedding.stepGrant',
      buttonKey: 'embedding.nextGrantQuery',
      value: profile
        ? hasGrant(profile, 'query', '')
          ? t('embedding.queryGrantAllowed')
          : t('embedding.queryGrantMissing')
        : '',
    })
  }
  steps.push({
    key: 'index',
    done: indexed,
    labelKey: 'embedding.stepIndex',
    buttonKey: 'embedding.nextIndex',
    value: totals
      ? t('embedding.coverageSummary', {
          roots: totals.roots,
          usable: totals.usable,
          total: totals.total,
        })
      : '',
  })
  return steps
})
const preIndexSteps = computed(() => setupSteps.value.filter((step) => step.key !== 'index'))
const preIndexDone = computed(() => preIndexSteps.value.every((step) => step.done))
const nextStep = computed<SetupStep | null>(
  () => setupSteps.value.find((step) => !step.done) ?? null,
)
const allStepsDone = computed(() => setupSteps.value.every((step) => step.done))
const remainingSteps = computed(() => setupSteps.value.filter((step) => !step.done))
const hasUsableVectors = computed(() => (coverageTotals.value?.usable ?? 0) > 0)
const remainingCount = computed(() => {
  const totals = coverageTotals.value
  return totals ? totals.pending + totals.failed + totals.refreshFailed : 0
})
const autoAddMissingCount = computed(() => {
  const profile = activeProfile.value
  if (
    !embeddingEnabled.value ||
    !embeddingAutoAfterUpdate.value ||
    !profile ||
    isLocalProfile(profile) ||
    !activeStatsMatch.value
  ) {
    return 0
  }
  return (embedding.stats?.roots ?? []).filter(
    (root) => root.available && root.usable > 0 && !hasGrant(profile, 'auto-add', root.scope),
  ).length
})
const showCompactStatus = computed(() => preIndexDone.value && coverageTotals.value !== null)
const visibleSteps = computed(() =>
  showCompactStatus.value ? remainingSteps.value : setupSteps.value,
)
const statusSummary = computed(() => {
  const totals = coverageTotals.value
  if (!totals) return ''
  if (allStepsDone.value) return t('embedding.statusReady')
  if (totals.usable === 0) return t('embedding.statusNotIndexed')
  return t('embedding.statusAvailable', {
    roots: totals.roots,
    usable: totals.usable,
    total: totals.total,
  })
})
const stepsOpen = ref(false)
const showStepsList = computed(() =>
  showCompactStatus.value ? !allStepsDone.value && stepsOpen.value : true,
)
watch(selectedRootId, () => {
  failuresOpen.value = false
})
const libraryAnchor = ref<HTMLElement | null>(null)
const libraryHighlight = ref(false)
const grantHighlightRootId = ref<number | null>(null)
const rootGrantOpen = reactive<Record<number, boolean>>({})
let libraryHighlightTimer = 0
let grantHighlightTimer = 0

function onRootGrantToggle(rootId: number, event: Event): void {
  rootGrantOpen[rootId] = (event.currentTarget as HTMLDetailsElement).open
}

function flashLibrary(): void {
  if (libraryHighlightTimer) window.clearTimeout(libraryHighlightTimer)
  libraryHighlight.value = false
  window.requestAnimationFrame(() => {
    libraryHighlight.value = true
    libraryHighlightTimer = window.setTimeout(() => {
      libraryHighlight.value = false
      libraryHighlightTimer = 0
    }, 1400)
  })
}

function focusLibraryCard(): void {
  const card = libraryAnchor.value?.closest('.settings-group') ?? libraryAnchor.value
  card?.scrollIntoView({ behavior: 'smooth', block: 'start' })
  flashLibrary()
}

function revealRootGrants(row: LibraryRow): void {
  selectedRootId.value = row.root.id
  if (grantHighlightTimer) window.clearTimeout(grantHighlightTimer)
  grantHighlightRootId.value = row.root.id
  grantHighlightTimer = window.setTimeout(() => {
    grantHighlightRootId.value = null
    grantHighlightTimer = 0
  }, 1600)
  flashLibrary()
  void nextTick(() => {
    const card = libraryAnchor.value?.closest('.settings-group')
    const target = card?.querySelector<HTMLElement>(`[data-grant-root="${row.root.id}"]`)
    if (target) target.scrollIntoView({ behavior: 'smooth', block: 'center' })
    else focusLibraryCard()
  })
}

function goToMissingRootGrant(): void {
  const row = rootGrantSummary.value.missing[0]
  if (row) revealRootGrants(row)
}

function goToMissingAutoAddGrant(): void {
  const profile = activeProfile.value
  if (!profile || !activeStatsMatch.value) return
  const missing = (embedding.stats?.roots ?? []).find(
    (root) => root.available && root.usable > 0 && !hasGrant(profile, 'auto-add', root.scope),
  )
  if (missing) {
    const row = libraryRows.value.find((item) => item.stat?.scope === missing.scope)
    if (row) selectedRootId.value = row.root.id
  }
  focusLibraryCard()
}

onUnmounted(() => {
  if (libraryHighlightTimer) window.clearTimeout(libraryHighlightTimer)
  if (grantHighlightTimer) window.clearTimeout(grantHighlightTimer)
})

function runNextStep(): void {
  const step = nextStep.value
  if (!step) return
  switch (step.key) {
    case 'enabled':
      embeddingEnabled.value = true
      break
    case 'model':
      openManager('embedding', 'add')
      break
    case 'credential': {
      const profile = activeProfile.value
      if (!profile || isLocalProfile(profile)) openManager('embedding', 'add')
      else openManager('embedding', 'key')
      break
    }
    case 'grant': {
      const profile = activeProfile.value
      if (profile) void toggleGrant(profile, 'query', '', true)
      break
    }
    case 'index': {
      const target =
        libraryRows.value.find((row) => row.coverage && row.hasWork && row.ready) ??
        libraryRows.value.find((row) => row.coverage && row.hasWork) ??
        libraryRows.value.find((row) => row.coverage)
      if (target) selectedRootId.value = target.root.id
      const card = libraryAnchor.value?.closest('.settings-group') ?? libraryAnchor.value
      card?.scrollIntoView({ behavior: 'smooth', block: 'start' })
      flashLibrary()
      break
    }
  }
}

const rerankCaps = reactive<Record<string, number>>({})
const rerankGrantBusy = reactive<Record<string, boolean>>({})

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
watch(
  [
    selectedRootId,
    () => activeProfile.value?.id ?? '',
    () => activeProfile.value?.revision ?? 0,
    () => job.lastDone,
  ],
  () => {
    void loadFailures()
  },
  { immediate: true },
)
onMounted(() => {
  void refreshAll().catch((err) => {
    toast.error(err)
  })
})

// ---------- 精排说明与授权 ----------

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
  if (!rerankActive.value || !rerank) {
    return local
      ? t('embedding.chainLocalOnly')
      : t('embedding.chainRemoteOnly', { origin: activeOrigin.value })
  }
  const cap = rerankEffectiveCap(rerank)
  const origin = rerankOriginLabel(rerank)
  return local
    ? t('embedding.chainLocalRerank', { origin, count: cap })
    : t('embedding.chainRemoteRerank', {
        embeddingOrigin: activeOrigin.value,
        origin,
        count: cap,
      })
})

const rerankModeDesc = computed(() => {
  if (rerankChoice.value === 'off') return ''
  const profile = activeRerankProfile.value
  if (!profile) return t('embedding.rerankModeDescMissingProfile')
  if (!profile.hasApiKey) return t('embedding.rerankModeDescMissingKey')
  return t('embedding.rerankModeDesc', {
    origin: rerankOriginLabel(profile),
    count: rerankEffectiveCap(profile),
  })
})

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
  const origin = embeddingOriginLabel(profile)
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

async function toggleGrant(
  profile: EmbeddingProfile,
  purpose: 'query' | 'build',
  scope: string,
  allow: boolean,
  rootId?: number,
): Promise<void> {
  const origin = embeddingOriginLabel(profile)
  try {
    if (allow) {
      const grantRoot =
        rootId == null ? null : library.roots.find((item) => item.id === rootId)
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

const buildableUnfinishedRows = computed(() =>
  libraryRows.value.filter((row) => row.ready && row.coverage !== null && row.hasWork),
)

function buildAllUnfinished(): void {
  const profile = activeProfile.value
  if (!profile || busy.value) return
  let queued = 0
  let skipped = 0
  for (const row of buildableUnfinishedRows.value) {
    const coverage = row.coverage
    if (!coverage) continue
    const mode = coverage.pending > 0 ? 'embed' : 'embed-retry'
    if (enqueueEmbed(row.root.id, mode, profile)) queued += 1
    else skipped += 1
  }
  if (queued === 0 && skipped > 0) toast.info(t('embedding.jobAlreadyQueued'))
}

async function startJob(
  rootId: number,
  mode: 'embed' | 'embed-retry' | 'embed-rebuild',
): Promise<void> {
  const r = library.roots.find((item) => item.id === rootId)
  const profile = activeProfile.value
  if (!r?.available || !profile) return
  if (mode === 'embed-rebuild') {
    try {
      await ElMessageBox.confirm(
        t('embedding.rebuildHint', {
          name: rootDisplayName(r),
          count: rootStatFor(rootId)?.total ?? r.imageCount,
          origin: embeddingOriginLabel(profile),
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

async function clearSpace(rootId: number, imageKey: string, count: number): Promise<void> {
  const r = library.roots.find((item) => item.id === rootId)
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
      :keys="['embeddingEnabled', 'embeddingProfileId', 'embeddingAutoAfterUpdate', 'embeddingConcurrency', 'embeddingSetupMode', 'rerankEnabled', 'rerankProfileId', 'rerankMode']"
    >
      <div
        class="embedding-mode-inline"
        setting-key="embeddingSetupMode"
        :title="t('embedding.setupModeHint')"
      >
        <span class="settings-desc">{{ t('embedding.setupModeLabel') }}</span>
        <el-radio-group
          v-model="setupMode"
          size="small"
          :aria-label="t('embedding.setupModeLabel')"
        >
          <el-radio-button value="simple">{{ t('embedding.setupModeSimple') }}</el-radio-button>
          <el-radio-button value="advanced">{{ t('embedding.setupModeAdvanced') }}</el-radio-button>
        </el-radio-group>
      </div>
    </SettingPageHeader>

    <div
      class="embedding-overview"
      :class="{ 'embedding-overview-compact': showCompactStatus }"
    >
        <div v-if="showCompactStatus" class="embedding-compact-head">
          <button
            v-if="!allStepsDone"
            type="button"
            class="embedding-compact-toggle"
            :aria-expanded="stepsOpen"
            :title="t('embedding.statusDetails')"
            @click="stepsOpen = !stepsOpen"
          >
            <ChevronDown
              :size="14"
              class="embedding-compact-chevron"
              :class="{ open: stepsOpen }"
              aria-hidden="true"
            />
            <component
              :is="hasUsableVectors ? CircleCheck : Circle"
              :size="15"
              class="embedding-compact-icon"
              :class="{ muted: !hasUsableVectors }"
              aria-hidden="true"
            />
            <span class="embedding-status-title">{{ t('embedding.statusTitle') }}</span>
            <span class="embedding-status-ready pending">{{ statusSummary }}</span>
            <span v-if="remainingCount > 0" class="embedding-status-remaining">
              {{ t('embedding.statusRemaining', { count: remainingCount }) }}
            </span>
          </button>
          <div v-else class="embedding-compact-toggle embedding-compact-static">
            <CircleCheck :size="15" class="embedding-compact-icon" aria-hidden="true" />
            <span class="embedding-status-title">{{ t('embedding.statusTitle') }}</span>
            <span class="embedding-status-ready">{{ statusSummary }}</span>
          </div>
          <el-button v-if="nextStep" size="small" type="primary" @click="runNextStep">
            {{ t(nextStep.buttonKey) }}
          </el-button>
        </div>
        <div v-else class="embedding-overview-head">
          <span class="embedding-status-title">{{ t('embedding.statusTitle') }}</span>
          <el-button v-if="nextStep" size="small" type="primary" @click="runNextStep">
            {{ t(nextStep.buttonKey) }}
          </el-button>
        </div>
        <ul v-if="showStepsList" class="embedding-steps">
          <li
            v-for="step in visibleSteps"
            :key="step.key"
            :class="{ done: step.done, next: nextStep?.key === step.key }"
          >
            <component :is="step.done ? CircleCheck : Circle" :size="14" aria-hidden="true" />
            <span class="embedding-step-label">{{ t(step.labelKey) }}</span>
            <span v-if="step.value" class="embedding-step-value">{{ step.value }}</span>
          </li>
        </ul>
    </div>

    <SettingCard :title="advancedMode ? t('embedding.basicSection') : t('embedding.simpleSectionTitle')">
      <SettingRow
        :label="advancedMode ? t('embedding.enabled') : t('embedding.simpleEnable')"
        setting-key="embeddingEnabled"
      >
        <el-switch
          v-model="embeddingEnabled"
          :aria-label="advancedMode ? t('embedding.enabled') : t('embedding.simpleEnable')"
        />
      </SettingRow>
      <SettingRow
        :label="advancedMode ? t('embedding.activeProfile') : t('embedding.simpleModelLabel')"
        setting-key="embeddingProfileId"
      >
        <div class="embedding-field-inline">
          <el-select
            v-model="embeddingProfileId"
            class="embedding-select"
            :aria-label="advancedMode ? t('embedding.activeProfile') : t('embedding.simpleModelLabel')"
            :placeholder="t('embedding.noProfile')"
            :disabled="!embeddingEnabled || !profiles.length"
          >
            <el-option
              v-for="profile in profiles"
              :key="profile.id"
              :label="profile.name"
              :value="profile.id"
            />
          </el-select>
          <el-button
            :title="t('embedding.managerSummary', {
              embedding: profiles.length,
              rerank: rerankProfileList.length,
            })"
            @click="openManager('embedding', profiles.length ? 'list' : 'add')"
          >
            <SlidersHorizontal :size="14" />&nbsp;{{
              profiles.length ? t('embedding.manageProfiles') : t('embedding.simpleAddModel')
            }}
          </el-button>
        </div>
      </SettingRow>
      <SettingRow v-if="showEmbeddingPrivacy && activeProfile" :label="t('embedding.grantQuery')">
        <el-switch
          :model-value="hasGrant(activeProfile, 'query', '')"
          :aria-label="t('embedding.grantQuery')"
          @change="(value: string | number | boolean) => toggleGrant(activeProfile!, 'query', '', Boolean(value))"
        />
      </SettingRow>

      <template v-if="activeProfile">
        <template v-if="devOptions && embeddingVerificationTools">
          <div class="embedding-verification">
            <span class="embedding-tag" :class="verificationClass(activeVerificationState)">
              {{ verificationStateLabel(activeVerificationState) }}
            </span>
            <span class="settings-desc">
              {{ t('embedding.recommendedThresholdShort', { value: activeRecommended.toFixed(2) }) }}
            </span>
            <button
              type="button"
              class="embedding-link-btn embedding-verification-toggle"
              :aria-expanded="verificationOpen"
              @click="verificationOpen = !verificationOpen"
            >
              <ChevronDown
                :size="14"
                class="embedding-verification-chevron"
                :class="{ open: verificationOpen }"
                aria-hidden="true"
              />
              {{ t('embedding.verificationDetails') }}
            </button>
          </div>
          <div v-if="verificationOpen" class="embedding-verification-details">
            <div v-if="verificationTimeText" class="settings-desc">
              {{ t('embedding.verifiedAtShort', { time: verificationTimeText }) }}
            </div>
            <div v-if="activeCalibrationSource" class="settings-desc">
              {{
                activeCalibrationSource === 'evaluated'
                  ? t('embedding.thresholdCalibrationSourceEvaluated')
                  : t('embedding.thresholdCalibrationSourceProvisional')
              }}
            </div>
            <div v-if="activeVerification?.qualityInvalidated" class="embedding-auto-warning">
              {{ t('embedding.verificationQualityInvalidated') }}
            </div>
            <div
              v-else-if="activeVerification?.endpointInvalidated"
              class="embedding-auto-warning"
            >
              {{ t('embedding.verificationEndpointInvalidated') }}
            </div>
            <div v-if="verificationSummaryText" class="settings-desc">
              {{ t('embedding.verificationSummaryLabel') }}: {{ verificationSummaryText }}
            </div>
            <div class="embedding-preset-actions">
              <el-button
                size="small"
                :loading="importingVerification"
                @click="importVerificationArtifact"
              >
                {{ t('embedding.verificationImport') }}
              </el-button>
            </div>
          </div>
        </template>
        <SettingRow :label="t('embedding.minSimilarity')" setting-key="minSimilarity">
          <MinSimilarityControl
            :model-value="activeMinSimilarity"
            :recommended="activeRecommended"
            :disabled="!embeddingEnabled"
            @update:model-value="onMinSimilarityChange"
          />
        </SettingRow>
        <div v-if="activeThresholdCustom" class="embedding-auto-warning">
          <span>
            {{ t('embedding.thresholdRecalibrateHint', { recommended: activeRecommended.toFixed(2) }) }}
          </span>
          <button
            type="button"
            class="embedding-link-btn"
            :disabled="!embeddingEnabled"
            @click="onMinSimilarityChange(activeRecommended)"
          >
            {{ t('embedding.thresholdUseRecommended') }}
          </button>
        </div>
      </template>
      <div v-if="embedding.error" class="embedding-error">
        {{ t('embedding.loadFailed') }}: {{ embedding.error }}
      </div>
    </SettingCard>

    <SettingCard
      :title="t('embedding.library')"
      :class="{ 'embedding-card-flash': libraryHighlight }"
    >
      <span ref="libraryAnchor" class="embedding-anchor" aria-hidden="true" />
      <div v-if="autoAddMissingCount > 0" class="embedding-auto-warning embedding-library-warning">
        <span>{{ t('embedding.autoAddMissingGrants', { count: autoAddMissingCount }) }}</span>
        <button type="button" class="embedding-link-btn" @click="goToMissingAutoAddGrant">
          {{ t('embedding.autoAddReview') }}
        </button>
      </div>
      <SettingRow
        class="embedding-auto-row"
        :label="t('embedding.autoAfterUpdate')"
        :desc="autoAfterUpdateDescText"
        setting-key="embeddingAutoAfterUpdate"
      >
        <el-switch
          v-model="embeddingAutoAfterUpdate"
          :aria-label="t('embedding.autoAfterUpdate')"
          :disabled="!embeddingEnabled"
        />
      </SettingRow>
      <SettingRow
        :label="t('embedding.concurrency')"
        :desc="concurrencyDescText"
        setting-key="embeddingConcurrency"
      >
        <div class="setting-inline">
          <el-input-number
            :model-value="embeddingConcurrency"
            :min="1"
            :max="concurrencyMax"
            :precision="0"
            :disabled="!embeddingEnabled"
            controls-position="right"
            class="num-input"
            :aria-label="t('embedding.concurrency')"
            @update:model-value="onConcurrencyInput"
          />
          <span class="setting-inline-note">{{ t('embedding.imagesUnit') }}</span>
        </div>
      </SettingRow>
      <div v-if="libraryRows.length" class="embedding-card-toolbar">
        <div class="embedding-library-summary">
          <span
            v-if="activeEmbedJob"
            class="embedding-library-job-status"
            role="status"
            aria-live="polite"
          >
            {{ activeEmbedJobText }}
          </span>
          <template v-else-if="unfinishedWorkRows.length > 0">
            <span>
              {{
                t('embedding.unfinishedSummary', {
                  count: unfinishedWorkRows.length,
                  pending: formatCount(unfinishedPendingTotal),
                })
              }}
            </span>
            <span v-if="unfinishedFailedTotal > 0" class="embedding-library-failed">
              {{ t('embedding.failedCount', { count: formatCount(unfinishedFailedTotal) }) }}
            </span>
          </template>
          <span v-else-if="hasCoverageRows">{{ t('embedding.allLibrariesIndexed') }}</span>
        </div>
        <el-button
          v-if="!activeEmbedJob && buildableUnfinishedRows.length > 0"
          size="small"
          type="primary"
          :disabled="busy"
          @click="buildAllUnfinished"
        >
          <Sparkles :size="14" />&nbsp;
          {{ t('embedding.buildAllUnfinished', { count: buildableUnfinishedRows.length }) }}
        </el-button>
      </div>
      <div v-if="!libraryRows.length" class="settings-desc">{{ t('embedding.noRoot') }}</div>
      <div v-else class="embedding-library-list">
        <template v-for="group in libraryGroups" :key="group.key">
          <button
            v-if="group.collapsible"
            type="button"
            class="embedding-library-group-toggle"
            :aria-expanded="!group.collapsed"
            @click="toggleCompletedGroup"
          >
            <span>{{ group.label }}</span>
            <ChevronDown
              :size="13"
              class="embedding-library-group-chevron"
              :class="{ open: !group.collapsed }"
              aria-hidden="true"
            />
          </button>
          <div v-else-if="group.label" class="embedding-library-group-label">{{ group.label }}</div>
          <div
            v-for="row in group.rows"
            :key="row.root.id"
            class="embedding-library-row"
            :class="{
              selected: selectedRootId === row.root.id,
              offline: !row.root.available,
              complete: row.complete,
              'not-started':
                !!row.coverage &&
                row.coverage.usable === 0 &&
                row.coverage.total > 0 &&
                !row.job,
              'job-active': !!row.job,
            }"
          >
            <button
              type="button"
              class="embedding-library-item"
              :aria-expanded="selectedRootId === row.root.id"
              :title="row.root.path"
              @click="toggleRoot(row.root.id)"
            >
              <span class="embedding-library-name">
                <strong>{{ rootDisplayName(row.root) }}</strong>
                <span v-if="row.root.id === library.activeRootId" class="embedding-tag">
                  {{ t('embedding.currentRoot') }}
                </span>
                <span v-if="!row.root.available" class="embedding-tag warn">
                  {{ t('embedding.rootOffline') }}
                </span>
              </span>
              <span v-if="row.root.available && row.coverage" class="embedding-library-metrics">
                <span class="embedding-library-usable">
                  {{
                    t('embedding.usableSummary', {
                      usable: formatCount(row.coverage.usable),
                      total: formatCount(row.coverage.total),
                    })
                  }}
                </span>
                <span
                  class="embedding-library-status"
                  :class="{ 'embedding-library-status-complete': row.complete && !row.job }"
                >
                  <template v-if="row.job">
                    <span class="embedding-library-status-running">{{ rowJobStatusText(row.job) }}</span>
                  </template>
                  <template v-else-if="row.complete">
                    <CircleCheck :size="13" aria-hidden="true" />
                    <span>{{ t('embedding.completed') }}</span>
                  </template>
                  <template v-else-if="row.coverage.total === 0">
                    <span>{{ t('embedding.emptyLibrary') }}</span>
                  </template>
                  <template v-else>
                    <span
                      v-if="row.coverage.usable === 0 && row.coverage.pending > 0"
                      class="embedding-library-not-started"
                    >
                      {{ t('embedding.notStarted') }}
                    </span>
                    <span v-if="row.coverage.pending > 0" class="embedding-library-pending">
                      {{ t('embedding.pendingCount', { count: formatCount(row.coverage.pending) }) }}
                    </span>
                    <span v-if="row.coverage.failed > 0" class="embedding-library-failed">
                      {{ t('embedding.failedCount', { count: formatCount(row.coverage.failed) }) }}
                    </span>
                    <span v-if="row.coverage.refreshFailed > 0" class="embedding-library-failed">
                      {{
                        t('embedding.refreshFailedCount', {
                          count: formatCount(row.coverage.refreshFailed),
                        })
                      }}
                    </span>
                  </template>
                </span>
              </span>
              <span v-else class="embedding-library-note">
                {{
                  row.root.available
                    ? t(activeProfile ? 'embedding.selectStatsHint' : 'embedding.noActiveStatsHint')
                    : t('embedding.rootOffline')
                }}
              </span>
              <span v-if="row.root.available && row.coverage" class="embedding-library-bar">
                <el-progress
                  class="embedding-library-progress"
                  :percentage="row.percent"
                  :show-text="false"
                  :stroke-width="5"
                />
              </span>
              <span v-if="row.root.available && row.coverage" class="embedding-library-percent">
                {{ row.percent }}%
              </span>
              <ChevronDown :size="15" class="embedding-library-chevron" aria-hidden="true" />
            </button>

            <div v-if="selectedRootId === row.root.id" class="embedding-library-body">
            <template v-if="row.root.available && row.stat">
              <template v-if="row.coverage">
                <div v-if="row.hintKey === 'embedding.needBuildGrant'" class="embedding-grant-callout">
                  <span class="settings-desc">{{ t(row.hintKey) }}</span>
                  <button type="button" class="embedding-link-btn" @click="revealRootGrants(row)">
                    {{ t('embedding.privacyRootReview') }}
                  </button>
                </div>
                <div class="embedding-actions">
                  <el-button
                    type="primary"
                    :disabled="!row.ready || busy || !row.hasWork"
                    @click="startJob(row.root.id, row.coverage.pending > 0 ? 'embed' : 'embed-retry')"
                  >
                    <Sparkles :size="15" />&nbsp;
                    {{
                      row.coverage.pending > 0
                        ? row.coverage.usable > 0
                          ? t('embedding.continueBuild')
                          : t('embedding.startBuild')
                        : row.coverage.failed > 0 || row.coverage.refreshFailed > 0
                          ? t('embedding.retryFailed')
                          : t('embedding.allUsable')
                    }}
                  </el-button>
                </div>
                <div
                  v-if="row.hintKey && row.hintKey !== 'embedding.needBuildGrant'"
                  class="settings-desc"
                >
                  {{ t(row.hintKey) }}
                </div>
              </template>
              <div v-else class="settings-desc">
                {{ t(activeProfile ? 'embedding.selectStatsHint' : 'embedding.noActiveStatsHint') }}
              </div>

              <details
                v-if="(showEmbeddingPrivacy && activeProfile) || (advancedMode && rerankActive && activeRerankProfile)"
                class="embedding-details embedding-root-grants"
                :class="{ 'embedding-grants-flash': grantHighlightRootId === row.root.id }"
                :data-grant-root="row.root.id"
                :open="rootGrantOpen[row.root.id] ?? (!advancedMode || grantHighlightRootId === row.root.id)"
                @toggle="onRootGrantToggle(row.root.id, $event)"
              >
                <summary class="embedding-details-summary">
                  <span>{{ t('embedding.rootGrantsTitle') }}</span>
                </summary>
                <div class="embedding-details-body">
                <div v-if="showEmbeddingPrivacy && activeProfile" class="embedding-grant-group">
                  <div class="embedding-grant-toggles">
                    <div class="embedding-grant-toggle">
                      <span class="settings-desc">{{ t('embedding.rootBuildGrantLabel') }}</span>
                      <el-switch
                        :model-value="hasGrant(activeProfile, 'build', rootScope(row))"
                        :aria-label="t('embedding.grantBuild')"
                        @change="(value: string | number | boolean) => toggleGrant(activeProfile!, 'build', rootScope(row), Boolean(value), row.root.id)"
                      />
                    </div>
                    <div class="embedding-grant-toggle">
                      <span class="settings-desc">{{ t('embedding.rootAutoAddGrantLabel') }}</span>
                      <el-switch
                        :model-value="hasGrant(activeProfile, 'auto-add', rootScope(row))"
                        :aria-label="t('embedding.grantAutoAdd')"
                        @change="(value: string | number | boolean) => toggleAutoAddGrant(activeProfile!, rootScope(row), Boolean(value), row.root.id)"
                      />
                    </div>
                  </div>
                </div>
                <div
                  v-if="advancedMode && rerankActive && activeRerankProfile"
                  class="embedding-grant-group"
                >
                  <div class="embedding-grant-toggles">
                    <div class="embedding-grant-toggle">
                      <span class="settings-desc">{{ t('embedding.rerankGrantLabel') }}</span>
                      <el-switch
                        :model-value="!!findGrant(activeRerankProfile, 'rerank', rootScope(row))"
                        :aria-label="t('embedding.grantRerank')"
                        :loading="rerankGrantBusy[rerankCapKey(activeRerankProfile.id, rootScope(row))]"
                        @change="(value: string | number | boolean) => toggleRerankGrant(activeRerankProfile!, rootScope(row), Boolean(value), row.root.id)"
                      />
                    </div>
                    <div class="embedding-grant-toggle">
                      <span class="settings-desc">{{ t('embedding.rerankGrantMaxLabel') }}</span>
                      <div class="embedding-grant-controls">
                        <el-input-number
                          size="small"
                          :min="1"
                          :max="50"
                          :precision="0"
                          :model-value="rerankCapFor(activeRerankProfile, rootScope(row))"
                          :aria-label="t('embedding.rerankGrantMaxLabel')"
                          @update:model-value="(value: number | undefined) => setRerankCap(activeRerankProfile!, rootScope(row), value)"
                        />
                        <el-button
                          v-if="findGrant(activeRerankProfile, 'rerank', rootScope(row)) && findGrant(activeRerankProfile, 'rerank', rootScope(row))!.maxItems !== rerankCapFor(activeRerankProfile, rootScope(row))"
                          size="small"
                          :loading="rerankGrantBusy[rerankCapKey(activeRerankProfile.id, rootScope(row))]"
                          @click="toggleRerankGrant(activeRerankProfile!, rootScope(row), true, row.root.id)"
                        >
                          {{ t('embedding.applyRerankCap') }}
                        </el-button>
                      </div>
                    </div>
                  </div>
                </div>
                </div>
              </details>

              <div v-if="failures && failures.total > 0" class="embedding-failures">
                <div class="embedding-failures-head">
                  <button
                    type="button"
                    class="embedding-failures-toggle"
                    :aria-expanded="failuresOpen"
                    @click="failuresOpen = !failuresOpen"
                  >
                    <ChevronDown
                      :size="14"
                      class="embedding-failures-chevron"
                      :class="{ open: failuresOpen }"
                      aria-hidden="true"
                    />
                    <strong>{{ t('embedding.failuresTitle') }}</strong>
                    <span class="settings-desc">
                      {{ t('embedding.failuresSummary', { total: failures.total }) }}
                    </span>
                  </button>
                  <el-button
                    size="small"
                    :loading="failureBusy === 'export'"
                    @click="exportFailures"
                  >
                    {{ t('embedding.failureExport') }}
                  </el-button>
                </div>
                <template v-if="failuresOpen">
                <div class="embedding-failure-kinds">
                  <button
                    type="button"
                    class="embedding-tag"
                    :class="{ current: failureKindFilter === '' }"
                    @click="failureKindFilter = ''"
                  >
                    {{ t('embedding.failureFilterAll') }} · {{ failures.counts.total }}
                  </button>
                  <button
                    v-for="entry in failureKindEntries"
                    :key="entry.kind"
                    type="button"
                    class="embedding-tag"
                    :class="{ current: failureKindFilter === entry.kind }"
                    @click="failureKindFilter = entry.kind"
                  >
                    {{ failureKindLabel(entry.kind) }} · {{ entry.count }}
                  </button>
                </div>
                <div class="settings-desc">{{ t('embedding.failureExportHint') }}</div>
                <div v-if="failureExport" class="embedding-failure-export">
                  <pre>{{ failureExport.json }}</pre>
                  <div class="embedding-preset-actions">
                    <el-button size="small" @click="copyFailureExport">
                      {{ t('embedding.failureExportCopy') }}
                    </el-button>
                    <el-button size="small" text @click="failureExport = null">
                      {{ t('embedding.failureExportClose') }}
                    </el-button>
                  </div>
                </div>
                <div class="embedding-failure-list">
                  <div
                    v-for="item in filteredFailureItems"
                    :key="item.rel"
                    class="embedding-failure-row"
                  >
                    <div class="embedding-failure-main">
                      <code :title="item.rel">{{ item.rel }}</code>
                      <span class="embedding-tag">{{ failureKindLabel(item.errorKind) }}</span>
                      <span class="settings-desc">
                        {{ t('embedding.failureStage', { stage: item.stage }) }}
                      </span>
                    </div>
                    <div class="settings-desc">
                      {{ t('embedding.failureErrorCode', { code: item.errorCode }) }}
                      <template v-if="item.errorMessage"> · {{ item.errorMessage }}</template>
                    </div>
                    <div class="embedding-preset-actions">
                      <el-button
                        size="small"
                        :disabled="!row.ready || busy"
                        @click="retryFailure(item)"
                      >
                        {{
                          item.errorKind === 'fileChanged'
                            ? t('embedding.failureReindex')
                            : t('embedding.failureRetry')
                        }}
                      </el-button>
                    </div>
                  </div>
                </div>
                </template>
              </div>
              <div v-else-if="failuresLoading" class="settings-desc">
                {{ t('embedding.failuresLoading') }}
              </div>
              <div v-else-if="failuresError" class="settings-desc">{{ failuresError }}</div>

              <details v-if="advancedMode" class="embedding-details">
                <summary class="embedding-details-summary">
                  <span>{{ t('embedding.advancedOps') }}</span>
                  <span v-if="row.stat.oldSpaces.length" class="embedding-tag">
                    {{ row.stat.oldSpaces.length }}
                  </span>
                </summary>
                <div class="embedding-details-body">
                  <div
                    v-if="row.coverage && row.coverage.pending > 0 && (row.coverage.failed > 0 || row.coverage.refreshFailed > 0)"
                    class="embedding-advanced-row"
                  >
                    <el-button
                      size="small"
                      :disabled="!row.ready || busy"
                      @click="startJob(row.root.id, 'embed-retry')"
                    >
                      {{ t('embedding.retryFailed') }}
                    </el-button>
                  </div>
                  <div v-if="row.coverage" class="embedding-advanced-row">
                    <el-button
                      size="small"
                      :disabled="!row.ready || busy || row.coverage.total === 0"
                      @click="startJob(row.root.id, 'embed-rebuild')"
                    >
                      {{ t('embedding.rebuild') }}
                    </el-button>
                  </div>
                  <div v-if="row.coverage" class="embedding-advanced-row">
                    <el-button
                      size="small"
                      type="danger"
                      plain
                      :disabled="busy || row.coverage.usable === 0"
                      @click="clearSpace(row.root.id, activeProfile?.imageKey ?? '', row.coverage.usable)"
                    >
                      {{ t('embedding.clearSpace') }}
                    </el-button>
                  </div>
                  <div v-if="row.stat.oldSpaces.length" class="embedding-old-spaces">
                    <div class="embedding-old-title">{{ t('embedding.oldSpaces') }}</div>
                    <div
                      v-for="space in row.stat.oldSpaces"
                      :key="space.imageKey"
                      class="embedding-old-row"
                    >
                      <div>
                        <code :title="space.imageKey">{{ shortKey(space.imageKey) }}</code>
                        <span class="settings-desc">
                          · {{ t('embedding.spaceMeta', { count: space.count, dim: space.dim, codec: space.codec }) }}
                        </span>
                      </div>
                      <el-button
                        size="small"
                        type="danger"
                        text
                        @click="clearSpace(row.root.id, space.imageKey, space.count)"
                      >
                        {{ t('embedding.clearSpace') }}
                      </el-button>
                    </div>
                  </div>
                </div>
              </details>
            </template>
            <div v-else class="settings-desc">{{ t('embedding.rootOffline') }}</div>
          </div>
          </div>
        </template>
      </div>
    </SettingCard>

    <SettingCard v-if="advancedMode" :title="t('embedding.rerankSection')">
      <SettingRow
        :label="t('embedding.rerankModeLabel')"
        :desc="rerankModeDesc || undefined"
        setting-key="rerankMode"
        alias-setting-key="rerankEnabled"
      >
        <el-radio-group
          v-model="rerankChoice"
          :aria-label="t('embedding.rerankModeLabel')"
          :disabled="!embeddingEnabled"
        >
          <el-radio-button value="off">{{ t('embedding.rerankOff') }}</el-radio-button>
          <el-radio-button value="manual">{{ t('embedding.rerankManual') }}</el-radio-button>
          <el-radio-button value="auto">{{ t('embedding.rerankAuto') }}</el-radio-button>
        </el-radio-group>
      </SettingRow>
      <SettingRow
        v-if="rerankChoice !== 'off'"
        :label="t('embedding.rerankProfile')"
        setting-key="rerankProfileId"
      >
        <div class="embedding-field-inline">
          <el-select
            v-model="rerankProfileId"
            class="embedding-select"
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
          <el-button
            :title="t('embedding.rerankProfilesDesc')"
            @click="openManager('rerank', 'list')"
          >
            <SlidersHorizontal :size="14" />&nbsp;{{ t('embedding.manageRerank') }}
          </el-button>
        </div>
      </SettingRow>
    </SettingCard>

    <SettingCard v-if="activeProfile" :title="t('embedding.privacy')">
      <div v-if="semanticChainText" class="embedding-chain-summary embedding-privacy-chain">
        <span class="embedding-chain-label">{{ t('embedding.chain') }}</span>
        <span>{{ semanticChainText }}</span>
      </div>

      <div v-if="advancedMode && rerankActive && activeRerankProfile" class="embedding-privacy-group">
        <div class="embedding-privacy-group-title">
          {{ t('embedding.privacyRerank') }} · {{ rerankOriginLabel(activeRerankProfile) }}
        </div>
        <div class="settings-desc">
          {{
            t('embedding.rerankPrivacyNote', {
              origin: rerankOriginLabel(activeRerankProfile),
              count: rerankEffectiveCap(activeRerankProfile),
            })
          }}
        </div>
      </div>

      <div
        v-if="advancedMode && (showEmbeddingPrivacy || rerankActive) && rootGrantSummary.total > 0"
        class="embedding-privacy-group"
      >
        <div class="embedding-privacy-group-title">{{ t('embedding.privacyRootGrants') }}</div>
        <div class="settings-desc">
          {{
            t('embedding.privacyRootSummary', {
              granted: rootGrantSummary.granted,
              total: rootGrantSummary.total,
            })
          }}
        </div>
        <div v-if="rootGrantSummary.missing.length > 0" class="embedding-auto-warning">
          <span>{{ t('embedding.privacyRootMissing', { count: rootGrantSummary.missing.length }) }}</span>
          <button type="button" class="embedding-link-btn" @click="goToMissingRootGrant">
            {{ t('embedding.privacyRootReview') }}
          </button>
        </div>
      </div>

      <div v-if="showEmbeddingPrivacy" class="settings-desc embedding-privacy-note">
        {{ t('embedding.keyHint') }}
      </div>
    </SettingCard>

    <EmbeddingManagerDialog v-model="managerOpen" :tab="managerTab" :start="managerStart" />
  </div>
</template>

<style src="./embedding/embedding.css"></style>