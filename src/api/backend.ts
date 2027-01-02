import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { open } from '@tauri-apps/plugin-dialog'

import { t } from '../i18n'
import type {
  ApiKeySaveResult,
  AppInfo,
  CacheJobMode,
  EmbeddingCatalog,
  EmbeddingIndexChanged,
  EmbeddingJobTarget,
  EmbeddingModelProgress,
  EmbeddingProfileInput,
  EmbeddingStats,
  EmbeddingTestResult,
  FailureExport,
  FailureList,
  FolderInfo,
  ImageItem,
  JobDone,
  JobProgress,
  LibraryChanged,
  OcrDocument,
  OcrModel,
  ProfileVerification,
  QualityVerificationArtifact,
  OcrStats,
  RerankProfileInput,
  RerankTestResult,
  RootInfo,
  RunningJob,
  SaveProfileResult,
  SaveRerankProfileResult,
  SavedTemplate,
  SemanticRerankResult,
  SemanticResult,
  TagInfo,
  UpdateCheckResult,
} from './types'

export function getAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>('get_app_info')
}

export function listRoots(): Promise<RootInfo[]> {
  return invoke<RootInfo[]>('list_roots')
}

export function addRoot(path: string): Promise<RootInfo> {
  return invoke<RootInfo>('add_root', { path })
}

export function removeRoot(rootId: number, deleteCache: boolean): Promise<void> {
  return invoke<void>('remove_root', { rootId, deleteCache })
}

/** 在系统资源管理器 / 访达中打开根目录 */
export function openRoot(rootId: number): Promise<void> {
  return invoke<void>('open_root', { rootId })
}

/** 一次返回目录（含子目录）全部图片，不分页。 */
export function getImages(rootId: number, folder: string): Promise<ImageItem[]> {
  return invoke<ImageItem[]>('get_images', { rootId, folder })
}

/** 跨根目录按文件名搜索（支持 * / ? 通配符）。 */
export function searchImages(query: string): Promise<ImageItem[]> {
  return invoke<ImageItem[]>('search_images', { query })
}

export function listFolders(rootId: number): Promise<FolderInfo[]> {
  return invoke<FolderInfo[]>('list_folders', { rootId })
}

export function revealImage(rootId: number, rel: string): Promise<void> {
  return invoke<void>('reveal_image', { rootId, rel })
}

export function copyImageFile(rootId: number, rel: string): Promise<void> {
  return invoke<void>('copy_image_file', { rootId, rel })
}

/** 把图片像素内容（位图）复制到系统剪贴板 */
export function copyImageContent(rootId: number, rel: string): Promise<void> {
  return invoke<void>('copy_image_content', { rootId, rel })
}

// ---------- 收藏 ----------

export function listFavoriteRels(rootId: number): Promise<string[]> {
  return invoke<string[]>('list_favorite_rels', { rootId })
}

export function listFavorites(rootId: number): Promise<ImageItem[]> {
  return invoke<ImageItem[]>('list_favorites', { rootId })
}

export function setFavorite(rootId: number, rel: string, favorite: boolean): Promise<void> {
  return invoke<void>('set_favorite', { rootId, rel, favorite })
}

export function clearFavorites(rootId: number): Promise<number> {
  return invoke<number>('clear_favorites', { rootId })
}

// ---------- 标签 ----------

export function listTags(rootId: number): Promise<TagInfo[]> {
  return invoke<TagInfo[]>('list_tags', { rootId })
}

export function createTag(rootId: number, name: string): Promise<TagInfo> {
  return invoke<TagInfo>('create_tag', { rootId, name })
}

export function renameTag(tagId: number, name: string): Promise<TagInfo> {
  return invoke<TagInfo>('rename_tag', { tagId, name })
}

export function mergeTags(
  rootId: number,
  sourceIds: number[],
  targetId: number | null,
  targetName: string | null,
): Promise<TagInfo> {
  return invoke<TagInfo>('merge_tags', { rootId, sourceIds, targetId, targetName })
}

export function deleteTag(tagId: number): Promise<void> {
  return invoke<void>('delete_tag', { tagId })
}

export function getImageTagNames(rootId: number, rel: string): Promise<string[]> {
  return invoke<string[]>('get_image_tag_names', { rootId, rel })
}

export function setImageTagNames(
  rootId: number,
  rel: string,
  names: string[],
): Promise<TagInfo[]> {
  return invoke<TagInfo[]>('set_image_tag_names', { rootId, rel, names })
}

export function listTagImages(rootId: number, tagId: number): Promise<ImageItem[]> {
  return invoke<ImageItem[]>('list_tag_images', { rootId, tagId })
}

// ---------- 设置 ----------

/** 一次性读取 settings 表中的全部键值（值均为字符串） */
export function getSettings(): Promise<Record<string, string>> {
  return invoke<Record<string, string>>('get_settings')
}

export function setSetting(key: string, value: string): Promise<void> {
  return invoke<void>('set_setting', { key, value })
}

export function setSettings(settings: Record<string, string>): Promise<void> {
  return invoke<void>('set_settings', { settings })
}

// ---------- 更新 ----------

/** 检测 GitHub 最新 Release 是否比当前版本更新 */
export function checkForUpdate(): Promise<UpdateCheckResult> {
  return invoke<UpdateCheckResult>('check_for_update')
}

/** 在系统默认浏览器中打开发布页（仅允许 Imagin 仓库的 Release 链接） */
export function openReleaseUrl(url: string): Promise<void> {
  return invoke<void>('open_release_url', { url })
}

/** 在系统默认浏览器中打开模型文档等 https 链接 */
export function openWebUrl(url: string): Promise<void> {
  return invoke<void>('open_web_url', { url })
}

export type CloseRequestAction = 'minimizeToTray' | 'close'

/** 响应“询问”关闭模式下的用户选择：隐藏到托盘或退出软件 */
export function resolveCloseRequest(action: CloseRequestAction): Promise<void> {
  return invoke<void>('resolve_close_request', { action })
}

export function startCacheJob(
  rootId: number,
  mode: CacheJobMode,
  target?: EmbeddingJobTarget | null,
): Promise<void> {
  const args: Record<string, unknown> = { rootId, mode }
  if (target) args.target = target
  return invoke<void>('start_cache_job', args)
}

export const ocrModel = () => invoke<OcrModel>('ocr_model_status')
export const installOcr = () => invoke<void>('download_ocr_model')
export const cancelOcrDownload = () => invoke<void>('cancel_ocr_download')
export const removeOcr = () => invoke<void>('remove_ocr_model')
export const ocrStats = (rootId: number) => invoke<OcrStats>('ocr_stats', { rootId })
export const ocrDocument = ({ rootId, rel }: ImageItem) =>
  invoke<OcrDocument | null>('ocr_document', { rootId, rel })

// ---------- 语义搜图 ----------

export function listEmbeddingCatalog(): Promise<EmbeddingCatalog> {
  return invoke<EmbeddingCatalog>('list_embedding_catalog')
}

export function saveEmbeddingProfile(input: EmbeddingProfileInput): Promise<SaveProfileResult> {
  return invoke<SaveProfileResult>('save_embedding_profile', { input })
}

export function deleteEmbeddingProfile(id: string): Promise<void> {
  return invoke<void>('delete_embedding_profile', { id })
}

export function setEmbeddingApiKey(profileId: string, key: string): Promise<ApiKeySaveResult> {
  return invoke<ApiKeySaveResult>('set_embedding_api_key', { profileId, key })
}

export function clearEmbeddingApiKey(profileId: string): Promise<void> {
  return invoke<void>('clear_embedding_api_key', { profileId })
}

export function testEmbeddingProfile(
  input: EmbeddingProfileInput,
  apiKey?: string,
): Promise<EmbeddingTestResult> {
  return invoke<EmbeddingTestResult>('test_embedding_profile', { input, apiKey: apiKey ?? null })
}

export function setEmbeddingGrant(
  profileId: string,
  revision: number,
  purpose: string,
  rootScope: string,
  allow: boolean,
  maxItems?: number | null,
): Promise<void> {
  return invoke<void>('set_embedding_grant', {
    profileId,
    revision,
    purpose,
    rootScope,
    allow,
    maxItems: maxItems ?? null,
  })
}

export function embeddingStats(profileId?: string | null): Promise<EmbeddingStats> {
  return invoke<EmbeddingStats>('embedding_stats', { profileId: profileId ?? null })
}

export function searchSemantic(query: string): Promise<SemanticResult> {
  return invoke<SemanticResult>('search_semantic', { query })
}

export function rerankSemantic(searchId: string): Promise<SemanticRerankResult> {
  return invoke<SemanticRerankResult>('rerank_semantic', { searchId })
}

export function clearSemanticSearch(searchId?: string | null): Promise<void> {
  return invoke<void>('clear_semantic_search', { searchId: searchId ?? null })
}

export function getEmbeddingVerification(
  profileId: string,
): Promise<ProfileVerification | null> {
  return invoke<ProfileVerification | null>('get_embedding_verification', { profileId })
}

export function importEmbeddingVerification(
  profileId: string,
  artifact: QualityVerificationArtifact,
): Promise<ProfileVerification> {
  return invoke<ProfileVerification>('import_embedding_verification', {
    profileId,
    artifact,
  })
}

export function listEmbeddingFailures(
  rootId: number,
  profileId?: string | null,
  limit?: number,
  offset?: number,
): Promise<FailureList> {
  return invoke<FailureList>('list_embedding_failures', {
    rootId,
    profileId: profileId ?? null,
    limit: limit ?? null,
    offset: offset ?? null,
  })
}

export function exportEmbeddingFailures(
  rootId: number,
  profileId?: string | null,
): Promise<FailureExport> {
  return invoke<FailureExport>('export_embedding_failures', {
    rootId,
    profileId: profileId ?? null,
  })
}

export function saveRerankProfile(input: RerankProfileInput): Promise<SaveRerankProfileResult> {
  return invoke<SaveRerankProfileResult>('save_rerank_profile', { input })
}

export function deleteRerankProfile(id: string): Promise<void> {
  return invoke<void>('delete_rerank_profile', { id })
}

export function setRerankApiKey(profileId: string, key: string): Promise<ApiKeySaveResult> {
  return invoke<ApiKeySaveResult>('set_rerank_api_key', { profileId, key })
}

export function clearRerankApiKey(profileId: string): Promise<void> {
  return invoke<void>('clear_rerank_api_key', { profileId })
}

export function testRerankProfile(
  input: RerankProfileInput,
  apiKey?: string,
): Promise<RerankTestResult> {
  return invoke<RerankTestResult>('test_rerank_profile', { input, apiKey: apiKey ?? null })
}

export function saveEmbeddingTemplate(
  id: string | null,
  kind: string,
  name: string,
  templateJson: string,
): Promise<SavedTemplate> {
  return invoke<SavedTemplate>('save_embedding_template', { id, kind, name, templateJson })
}

export function deleteEmbeddingTemplate(id: string): Promise<void> {
  return invoke<void>('delete_embedding_template', { id })
}

export async function onEmbeddingIndexChanged(
  cb: (payload: EmbeddingIndexChanged) => void,
): Promise<Unlisten> {
  return listen<EmbeddingIndexChanged>('embedding-index-changed', (event) => cb(event.payload))
}

export function downloadEmbeddingModel(packId: string): Promise<void> {
  return invoke<void>('download_embedding_model', { packId })
}

export function cancelEmbeddingModelDownload(): Promise<void> {
  return invoke<void>('cancel_embedding_model_download')
}

export function removeEmbeddingModel(packId: string): Promise<void> {
  return invoke<void>('remove_embedding_model', { packId })
}

export async function onEmbeddingModelProgress(
  cb: (payload: EmbeddingModelProgress) => void,
): Promise<Unlisten> {
  return listen<EmbeddingModelProgress>('embedding-model-progress', (event) => cb(event.payload))
}

export async function onEmbeddingModelsChanged(cb: () => void): Promise<Unlisten> {
  return listen('embedding-models-changed', () => cb())
}

export function cancelCacheJob(): Promise<boolean> {
  return invoke<boolean>('cancel_cache_job')
}

export function pauseCacheJob(): Promise<boolean> {
  return invoke<boolean>('pause_cache_job')
}

export function resumeCacheJob(): Promise<boolean> {
  return invoke<boolean>('resume_cache_job')
}

export function getJobStatus(): Promise<RunningJob | null> {
  return invoke<RunningJob | null>('get_job_status')
}

/** 同步托盘菜单语言（Rust 侧重建菜单文案） */
export function setTrayLanguage(locale: string): Promise<void> {
  return invoke<void>('set_tray_language', { locale })
}

export async function pickFolder(): Promise<string | null> {
  const picked = await open({
    directory: true,
    multiple: false,
    title: t('api.pickFolderTitle'),
  })
  return typeof picked === 'string' && picked.length > 0 ? picked : null
}

type Unlisten = UnlistenFn

export async function onJobProgress(cb: (payload: JobProgress) => void): Promise<Unlisten> {
  return listen<JobProgress>('job-progress', (event) => cb(event.payload))
}

export async function onJobDone(cb: (payload: JobDone) => void): Promise<Unlisten> {
  return listen<JobDone>('job-done', (event) => cb(event.payload))
}

export async function onLibraryChanged(cb: (payload: LibraryChanged) => void): Promise<Unlisten> {
  return listen<LibraryChanged>('library-changed', (event) => cb(event.payload))
}

/** 后端在“询问”关闭模式下拦截关闭请求后触发 */
export async function onCloseRequested(cb: () => void): Promise<Unlisten> {
  return listen('close-requested', () => cb())
}
