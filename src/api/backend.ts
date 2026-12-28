import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { open } from '@tauri-apps/plugin-dialog'

import { t } from '../i18n'
import type {
  AppInfo,
  CacheJobMode,
  FolderInfo,
  ImageItem,
  JobDone,
  JobProgress,
  LibraryChanged,
  OcrDocument,
  OcrModel,
  OcrStats,
  RootInfo,
  RunningJob,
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

export type CloseRequestAction = 'minimizeToTray' | 'close'

/** 响应“询问”关闭模式下的用户选择：隐藏到托盘或退出软件 */
export function resolveCloseRequest(action: CloseRequestAction): Promise<void> {
  return invoke<void>('resolve_close_request', { action })
}

export function startCacheJob(rootId: number, mode: CacheJobMode): Promise<void> {
  return invoke<void>('start_cache_job', { rootId, mode })
}

export const ocrModel = () => invoke<OcrModel>('ocr_model_status')
export const installOcr = () => invoke<void>('download_ocr_model')
export const cancelOcrDownload = () => invoke<void>('cancel_ocr_download')
export const removeOcr = () => invoke<void>('remove_ocr_model')
export const ocrStats = (rootId: number) => invoke<OcrStats>('ocr_stats', { rootId })
export const ocrDocument = ({ rootId, rel }: ImageItem) =>
  invoke<OcrDocument | null>('ocr_document', { rootId, rel })

export function cancelCacheJob(): Promise<boolean> {
  return invoke<boolean>('cancel_cache_job')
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
