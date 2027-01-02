export interface AppInfo {
  version: string
  protocolBase: string
}

/** 后端返回的结构化错误：前端按 code 映射本地化文案，detail 为可选原始细节 */
export interface BackendError {
  code: string
  detail?: string
}

export interface RootInfo {
  id: number
  path: string
  name: string
  imageCount: number
  thumbCount: number
  addedAt: number
  /** 文件夹路径当前是否可访问（移动硬盘/网络盘断开、目录被移动时为 false） */
  available: boolean
}

export interface ImageItem {
  matched?: 'ocr' | 'filename' | 'both'
  snippet?: string | null
  /** 语义搜索结果相似度（仅语义模式） */
  score?: number | null
  /** 所属根目录 id（跨根目录搜索时结果可能来自不同根） */
  rootId: number
  rel: string
  name: string
  ext: string
  size: number
  mtime: number
  /** 修改时间在毫秒内的纳秒余数，与 mtime、size 一起构成原图缓存版本 */
  mtimeRemNs: number
  width: number | null
  height: number | null
  hasThumb: boolean
  /** 缩略图版本号（缓存生成/重建时间）；hasThumb 为 false 时为 0 */
  thumbVersion: number
}

export interface FolderInfo {
  rel: string
  name: string
  count: number
}

export interface TagInfo {
  id: number
  name: string
  count: number
  createdAt: number
}

/** 缓存维护模式：更新索引 / 重建缓存 / 扫描缓存 / 清理缓存 */
export type OcrMode = 'ocr' | 'ocr-rebuild' | 'ocr-clear'
export type EmbedMode = 'embed' | 'embed-retry' | 'embed-rebuild' | 'embed-clear'
export type CacheJobMode = 'update' | 'rebuild' | 'scan-cache' | 'clean' | OcrMode | EmbedMode

export interface OcrModel {
  installed: boolean
  downloading: boolean
  downloaded: number
  total: number
}

export interface OcrStats {
  recognized: number
  withText: number
  pending: number
  failed: number
}

export interface OcrDocument {
  text: string
  profile: string
  recognizedAt: number
}

export type JobOutcome = 'completed' | 'partialFailure' | 'failed' | 'cancelled'

export interface RunningJob {
  rootId: number
  mode: CacheJobMode
  phase: string
  target?: EmbeddingJobTarget | null
  paused?: boolean
}

export interface JobProgress {
  rootId: number
  phase: string
  mode: CacheJobMode
  total: number
  processed: number
  succeeded: number
  failed: number
  /** Items skipped without a stored result (stale/changed file or cancellation). */
  skipped: number
  /** 按小图跳过策略未生成缩略图的任务数（属于 processed/total 的一部分） */
  thumbSkipped: number
  /** 增量扫描中未变化的源文件数（不计入 total/processed） */
  unchanged: number
  added: number
  updated: number
  removed: number
  cleanedThumbs: number
  scanErrors: number
  paused: boolean
  elapsedMs: number
}

export interface JobDone {
  rootId: number
  mode: CacheJobMode
  target?: EmbeddingJobTarget | null
  /** 更新索引任务产生的增量变更清单 ID（仅完整更新且有变更时） */
  updateId?: string | null
  cancelled: boolean
  error: BackendError | null
  outcome: JobOutcome
  total: number
  processed: number
  succeeded: number
  failed: number
  /** Items skipped without a stored result (stale/changed file or cancellation). */
  skipped: number
  /** 按小图跳过策略未生成缩略图的任务数（属于 processed/total 的一部分） */
  thumbSkipped: number
  /** 增量扫描中未变化的源文件数（不计入 total/processed） */
  unchanged: number
  added: number
  updated: number
  removed: number
  cleanedThumbs: number
  scanErrors: number
  scanComplete: boolean
  scanErrorSamples: string[]
  elapsedMs: number
}

export interface LibraryChanged {
  rootId: number
}

export interface UpdateCheckResult {
  currentVersion: string
  /** 远端最新版本（tag 去掉前缀 v）；远端暂无 Release 时为 null */
  latestVersion: string | null
  /** 远端 Release 的原始 tag（如 v0.2.0） */
  latestTag: string | null
  updateAvailable: boolean
  releaseName: string | null
  /** Release 页面链接；暂无 Release 时指向仓库 Releases 列表页 */
  releaseUrl: string
  publishedAt: string | null
}

// ---------- 语义搜图（嵌入配置 / 模板 / 自动授权） ----------

export interface EmbeddingDefaults {
  dim: number
  queryInstruction: string
  docInstruction: string
  maxSide: number
  format: 'jpeg' | 'png' | 'webp' | string
  quality: number
}

export interface HeaderTemplate {
  name: string
  value: string
}

export interface EmbeddingRequestTemplate {
  url: string
  headers: HeaderTemplate[]
  imageBody: string
  textBody: string
}

export interface EmbeddingResponseTemplate {
  embeddingPath: string
}

export type VerificationState = 'unverified' | 'endpointVerified' | 'qualityVerified'

export interface ThresholdCalibration {
  recommended: number
  source: string
  evaluatedAt?: string | null
  datasetVersion?: string | null
  model?: string | null
  deploymentRevision?: string | null
  strategy?: string | null
  summary?: string | null
}

export interface EmbeddingTemplate {
  schemaVersion: number
  id: string
  name: string
  modalities: string[]
  model: string
  deploymentRevision: string
  defaults: EmbeddingDefaults
  request: EmbeddingRequestTemplate
  response: EmbeddingResponseTemplate
  docsUrl?: string | null
  verifiedAt?: string | null
  endpointVerifiedAt?: string | null
  qualityVerifiedAt?: string | null
  verificationSummary?: string | null
  thresholdCalibration?: ThresholdCalibration | null
}

export interface RerankDefaults {
  instruction: string
  maxSide: number
  format: string
  quality: number
}

export interface RerankRequestTemplate {
  url: string
  headers: HeaderTemplate[]
  body: string
  documentTemplate: string
}

export interface RerankResponseTemplate {
  listPath: string
  scorePath: string
  indexPath: string
  order: 'index' | 'input' | string
  scoreTransform: 'none' | 'sigmoid' | string
}

export interface RerankTemplate {
  schemaVersion: number
  id: string
  name: string
  model: string
  deploymentRevision: string
  defaults: RerankDefaults
  request: RerankRequestTemplate
  response: RerankResponseTemplate
  docsUrl?: string | null
  verifiedAt?: string | null
  endpointVerifiedAt?: string | null
  qualityVerifiedAt?: string | null
  verificationSummary?: string | null
}

export interface EmbeddingPreset extends EmbeddingTemplate {
  supportsImage: boolean
  verified: boolean
  verificationState: VerificationState
  recommendedMinSimilarity: number
}

export interface RerankPreset extends RerankTemplate {
  verified: boolean
  verificationState: VerificationState
}

export interface RerankProfileConfig {
  template: RerankTemplate
  model: string
  deploymentRevision: string
  instruction: string
  maxSide: number
  format: string
  quality: number
}

export interface RerankProfile {
  id: string
  name: string
  revision: number
  config: RerankProfileConfig
  hasApiKey: boolean
  createdAt: number
  updatedAt: number
}

export interface RerankProfileInput {
  id?: string | null
  name: string
  config: RerankProfileConfig
}

export interface SaveRerankProfileResult {
  profile: RerankProfile
  revisionChanged: boolean
}

export interface RerankTestResult {
  count: number
  origin: string
  ms: number
}

export interface LocalPackFile {
  name: string
  url: string
  size: number
  sha256: string
}

export interface LocalLicense {
  name: string
  url: string
}

export interface LocalPreprocess {
  version: number
  shortestSide: number
  cropSize: number
  resize: 'shortest_side_then_center_crop' | 'direct' | string
  mean: number[]
  std: number[]
  interpolation: 'bicubic' | 'bilinear' | 'nearest' | string
}

export interface LocalTokenizerSpec {
  kind: string
  vocab: string
  maxTokens: number
  lowercase: boolean
  dtype: 'int64' | 'int32' | string
}

export interface LocalProjection {
  file: string
  inDim: number
  outDim: number
  biasFile?: string | null
}

export interface LocalVisionSpec {
  file: string
  input: string
  output: string
  pooling: 'none' | 'mean' | 'cls' | string
  projection?: LocalProjection | null
}

export interface LocalTextSpec {
  file: string
  inputIds: string
  attentionMask: string
  tokenTypeIds?: string | null
  output: string
  pooling: 'none' | 'mean' | 'cls' | string
  projection?: LocalProjection | null
}

export interface LocalPackManifest {
  schemaVersion: number
  id: string
  version: string
  displayName: string
  dim: number
  modalities: string[]
  instructionAware: boolean
  queryTemplate: string
  preprocess: LocalPreprocess
  tokenizer: LocalTokenizerSpec
  vision: LocalVisionSpec
  text: LocalTextSpec
  files: LocalPackFile[]
  license?: LocalLicense | null
  docsUrl?: string | null
  verifiedAt?: string | null
  endpointVerifiedAt?: string | null
  qualityVerifiedAt?: string | null
  verificationSummary?: string | null
  thresholdCalibration?: ThresholdCalibration | null
}

export interface LocalPackInfo extends LocalPackManifest {
  installed: boolean
  downloading: boolean
  downloaded: number
  total: number
  verificationState: VerificationState
  recommendedMinSimilarity: number
}

export interface EmbeddingModelProgress {
  packId: string
  phase: string
  fileIndex: number
  fileCount: number
  downloadedBytes: number
  totalBytes: number
  error?: string | null
}

export interface EmbeddingProfileConfig {
  kind?: 'remote' | 'local' | string
  source: 'preset' | 'custom' | 'local' | string
  presetId?: string | null
  template: EmbeddingTemplate
  model: string
  deploymentRevision: string
  dim: number
  queryInstruction: string
  docInstruction: string
  maxSide: number
  format: string
  quality: number
  minSimilarity?: number | null
  localPack?: LocalPackManifest | null
}

export interface EmbeddingProfile {
  id: string
  kind: 'remote' | 'local' | string
  name: string
  revision: number
  imageKey: string
  textKey: string
  config: EmbeddingProfileConfig
  hasApiKey: boolean
  createdAt: number
  updatedAt: number
}

export interface EmbeddingProfileInput {
  id?: string | null
  name: string
  config: EmbeddingProfileConfig
}

export interface SaveProfileResult {
  profile: EmbeddingProfile
  imageKeyChanged: boolean
  textKeyChanged: boolean
  needsRebuild: boolean
}

export interface SavedTemplate {
  id: string
  kind: 'embedding' | 'rerank' | string
  name: string
  templateJson: string
  createdAt: number
  updatedAt: number
}

export type EmbeddingPurpose = 'query' | 'build' | 'auto-add' | 'rerank'

export interface GrantInfo {
  profileId: string
  revision: number
  purpose: EmbeddingPurpose
  origin: string
  rootScope: string
  maxItems: number | null
}

export interface EmbeddingCatalog {
  embeddingPresets: EmbeddingPreset[]
  rerankPresets: RerankPreset[]
  localPacks: LocalPackInfo[]
  profiles: EmbeddingProfile[]
  rerankProfiles: RerankProfile[]
  savedTemplates: SavedTemplate[]
  grants: GrantInfo[]
  verifications: ProfileVerification[]
}

export interface VerificationRecord {
  kind: 'endpoint' | 'quality' | string
  state: VerificationState
  configHash: string
  model: string
  deploymentRevision: string
  presetVersion: string
  verifiedAt: number
  summary: Record<string, unknown>
  valid: boolean
}

export interface ProfileVerification {
  profileId: string
  state: VerificationState
  endpoint: VerificationRecord | null
  quality: VerificationRecord | null
  endpointInvalidated: boolean
  qualityInvalidated: boolean
  recommendedMinSimilarity: number
  thresholdCalibration: ThresholdCalibration | null
  configHash: string | null
  model: string
  deploymentRevision: string
  presetVersion: string
}

export interface QualityVerificationArtifact {
  schemaVersion: number
  configHash: string
  model: string
  deploymentRevision: string
  presetVersion: string
  variant: string
  datasetVersion: string
  datasetQueries: number
  datasetImages: number
  recommendedMinSimilarity: number
  recommendedStrategy: string
  verifiedAt: number
  summary: Record<string, number | null>
  note: string
}

export interface ApiKeySaveResult {
  persisted: boolean
}

export interface EmbeddingTestResult {
  dim: number
  origin: string
  imageMs: number
  textMs: number
}

export interface SpaceInfo {
  imageKey: string
  count: number
  dim: number
  codec: string
}

export interface RootEmbeddingStats {
  rootId: number
  scope: string
  available: boolean
  total: number
  usable: number
  pending: number
  failed: number
  refreshFailed: number
  oldSpaces: SpaceInfo[]
}

export interface EmbeddingStats {
  profileId: string | null
  profileName: string | null
  imageKey: string | null
  dim: number | null
  roots: RootEmbeddingStats[]
}

export interface EmbeddingJobTarget {
  profileId?: string | null
  revision?: number | null
  imageKey: string
  trigger?: 'manual' | 'auto' | string | null
  updateId?: string | null
  rel?: string | null
}

export interface FailureRecord {
  rel: string
  errorCode: string
  errorKind: string
  errorMessage: string | null
  stage: string
  updatedAt: number
}

export interface FailureCounts {
  total: number
  byKind: Record<string, number>
}

export interface FailureList {
  total: number
  counts: FailureCounts
  items: FailureRecord[]
}

export interface FailureExport {
  schemaVersion: number
  generatedAt: number
  rootId: number
  profileId: string
  imageKey: string
  counts: FailureCounts
  items: FailureRecord[]
  json: string
}

export interface EmbeddingIndexChanged {
  rootId: number
  imageKey: string
  vectorGeneration: number
}

export interface SemanticCoverage {
  total: number
  usable: number
  pending: number
  failed: number
  refreshFailed: number
}

export interface SemanticResult {
  items: ImageItem[]
  imageKey: string
  searchId: string | null
  profileName: string
  coverage: SemanticCoverage
  skippedRoots: number[]
}

export interface SemanticRerankResult {
  searchId: string
  items: ImageItem[]
  rerankedCount: number
  rerankProfileName: string
  imageKey: string
}
