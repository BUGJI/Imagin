import { computed, reactive, ref, shallowRef } from 'vue'

import * as api from '../api/backend'
import type {
  BackendError,
  FolderInfo,
  ImageItem,
  RootInfo,
  SemanticCoverage,
} from '../api/types'
import { setProtocolBase } from '../utils/url'
import { favorites, loadFavoriteRelsForRoots, loadFavorites } from './favorites'
import { loadTags, tagState } from './tags'
import { toast } from './toast'

const LAST_ROOT_KEY = 'imagin.lastRoot'

export type LibraryView = 'folder' | 'favorites' | 'tag'
export type SearchMode = 'keyword' | 'semantic'

interface LibraryState {
  booted: boolean
  roots: RootInfo[]
  activeRootId: number | null
  total: number
  /** 已生效的搜索词（回车后才写入）；为空表示普通目录/收藏/标签浏览 */
  query: string
  /** 搜索框模式：关键词（默认）或语义（按画面搜）；只在会话中保留 */
  searchMode: SearchMode
  /** 语义搜索最近一次结果的覆盖统计与配置信息 */
  semanticCoverage: SemanticCoverage | null
  semanticProfileName: string
  semanticImageKey: string
  semanticSkippedRoots: number[]
  semanticError: BackendError | null
  semanticQueried: boolean
  /** 索引变化后语义结果不会自动重发查询，仅提示用户重新提交 */
  semanticStale: boolean
  /** 后端为当前语义结果签发的短期精排快照 ID */
  semanticSearchId: string | null
  semanticReranked: boolean
  semanticRerankedCount: number
  semanticRerankProfileName: string
  semanticRerankLoading: boolean
  semanticRerankError: BackendError | null
  folder: string
  folders: FolderInfo[]
  /** 当前浏览视图：整个/子目录、我的收藏、某个标签 */
  view: LibraryView
  activeTagId: number | null
  activeTagName: string
  loadingImages: boolean
}

export const library = reactive<LibraryState>({
  booted: false,
  roots: [],
  activeRootId: null,
  total: 0,
  query: '',
  searchMode: 'keyword',
  semanticCoverage: null,
  semanticProfileName: '',
  semanticImageKey: '',
  semanticSkippedRoots: [],
  semanticError: null,
  semanticQueried: false,
  semanticStale: false,
  semanticSearchId: null,
  semanticReranked: false,
  semanticRerankedCount: 0,
  semanticRerankProfileName: '',
  semanticRerankLoading: false,
  semanticRerankError: null,
  folder: '',
  folders: [],
  view: 'folder',
  activeTagId: null,
  activeTagName: '',
  loadingImages: false,
})

function resetSemanticState(): void {
  const staleSearchId = library.semanticSearchId
  library.semanticCoverage = null
  library.semanticProfileName = ''
  library.semanticImageKey = ''
  library.semanticSkippedRoots = []
  library.semanticError = null
  library.semanticQueried = false
  library.semanticStale = false
  library.semanticSearchId = null
  library.semanticReranked = false
  library.semanticRerankedCount = 0
  library.semanticRerankProfileName = ''
  library.semanticRerankLoading = false
  library.semanticRerankError = null
  if (staleSearchId) {
    void api.clearSemanticSearch(staleSearchId).catch(() => {})
  }
}

/**
 * 当前视图的完整图片列表（一次性加载，不分页）。
 * 使用 shallowRef 避免上万条记录被深度代理，整体替换而非 push。
 */
export const imageItems = shallowRef<ImageItem[]>([])
/** 搜索框即时输入内容（与已生效的 library.query 分离，回车才应用） */
export const searchText = ref('')
export const appVersion = ref('')

export const activeRoot = computed<RootInfo | null>(
  () => library.roots.find((r) => r.id === library.activeRootId) ?? null,
)

let rootsSeq = 0
let loadSeq = 0
let folderSeq = 0

function setItems(list: ImageItem[]): void {
  imageItems.value = list
  library.total = list.length
}

/** 拉取当前视图的全部图片（目录 / 收藏 / 标签 / 跨根目录搜索），一次性加载不设分页。 */
async function loadImages(silent = false): Promise<void> {
  const rootId = library.activeRootId
  const seq = ++loadSeq
  if (rootId === null || (!library.query && activeRoot.value?.available === false)) {
    setItems([])
    library.loadingImages = false
    return
  }

  // 如果替代了尚未完成的前台请求，接管它的加载提示和失败处理。
  const background = silent && !library.loadingImages
  if (!background) library.loadingImages = true
  try {
    const view = library.view
    if (view === 'favorites') {
      await loadFavorites(rootId)
      if (seq !== loadSeq) return
      setItems(favorites.items)
      return
    }
    if (view === 'tag' && library.activeTagId !== null) {
      const items = await api.listTagImages(rootId, library.activeTagId)
      if (seq !== loadSeq) return
      setItems(items)
      return
    }
    if (library.query !== '') {
      if (library.searchMode === 'semantic') {
        try {
          const result = await api.searchSemantic(library.query)
          if (seq !== loadSeq) return
          resetSemanticState()
          library.semanticCoverage = result.coverage
          library.semanticProfileName = result.profileName
          library.semanticImageKey = result.imageKey
          library.semanticSkippedRoots = result.skippedRoots
          library.semanticQueried = true
          library.semanticSearchId = result.searchId ?? null
          const hits = new Set<number>()
          for (const item of result.items) hits.add(item.rootId ?? rootId)
          void loadFavoriteRelsForRoots([...hits])
          setItems(result.items)
        } catch (err) {
          if (seq !== loadSeq) return
          resetSemanticState()
          library.semanticError = err as BackendError
          library.semanticQueried = true
          setItems([])
        }
        return
      }
      // 跨根目录混合搜索，含 * 或 ? 时只匹配文件名。
      const items = await api.searchImages(library.query)
      if (seq !== loadSeq) return
      // 仅补齐命中图库的星标，不阻塞搜索结果显示，也不在启动时遍历所有图库发请求。
      const hits = new Set<number>()
      for (const item of items) hits.add(item.rootId ?? rootId)
      void loadFavoriteRelsForRoots([...hits])
      setItems(items)
      return
    }
    const items = await api.getImages(rootId, library.folder)
    if (seq !== loadSeq) return
    setItems(items)
  } catch (err) {
    if (seq !== loadSeq) return
    if (background) {
      console.error('刷新图库失败', err)
      return
    }
    setItems([])
    toast.error(err)
  } finally {
    if (seq === loadSeq) library.loadingImages = false
  }
}

/** 重新加载当前视图（收藏状态变化、标签增删后调用）。 */
export async function reloadCurrentView(): Promise<void> {
  await loadImages()
}

/**
 * 后台任务（扫描 / 生成缩略图）结束后静默刷新当前视图：
 * 一次性重新取全量列表，不显示加载遮罩、不重置滚动位置（列表顺序不变，同一卡片仍在原处）。
 */
async function refreshAfterLibraryChange(): Promise<void> {
  // 语义结果依赖查询向量；索引变化只标记过期，不自动重发远端查询。
  if (library.searchMode === 'semantic' && library.query !== '') {
    markSemanticStale()
    return
  }
  await loadImages(true)
}

/** 收藏视图下把收藏 store 的最新列表同步到网格。 */
export function syncFavoritesItems(): void {
  if (library.view !== 'favorites') return
  setItems(favorites.items)
}

/** 标签重命名后同步当前标签视图标题（仅匹配当前查看的标签）。 */
export function syncActiveTagName(tagId: number, name: string): void {
  if (library.view === 'tag' && library.activeTagId === tagId) {
    library.activeTagName = name
  }
}

async function loadFolders(rootId: number): Promise<void> {
  const seq = ++folderSeq
  if (activeRoot.value?.available === false) {
    library.folders = []
    return
  }
  try {
    const folders = await api.listFolders(rootId)
    if (seq !== folderSeq || library.activeRootId !== rootId) return
    library.folders = folders
  } catch {
    if (seq === folderSeq && library.activeRootId === rootId) library.folders = []
  }
}

export async function refreshFolders(): Promise<void> {
  const rootId = library.activeRootId
  if (rootId !== null) await loadFolders(rootId)
}

function resetSearchImmediately(): void {
  library.query = ''
  searchText.value = ''
  resetSemanticState()
}

async function setActive(id: number | null): Promise<void> {
  library.activeRootId = id
  try {
    if (id !== null) localStorage.setItem(LAST_ROOT_KEY, String(id))
  } catch {
    // 记忆上次选择是可选功能，存储受限时仍需完成目录切换。
  }
  library.query = ''
  searchText.value = ''
  resetSemanticState()
  library.folder = ''
  library.folders = []
  library.view = 'folder'
  library.activeTagId = null
  library.activeTagName = ''
  setItems([])
  if (id !== null) {
    void loadFolders(id)
    void loadTags(id)
    void loadFavorites(activeRoot.value?.available === false ? null : id)
  } else {
    folderSeq++
    void loadTags(null)
    void loadFavorites(null)
  }
  await loadImages()
}

export async function bootLibrary(): Promise<void> {
  const info = await api.getAppInfo()
  setProtocolBase(info.protocolBase)
  appVersion.value = info.version

  const roots = await api.listRoots()
  library.roots = roots

  let saved: number | null = null
  try {
    saved = Number(localStorage.getItem(LAST_ROOT_KEY))
  } catch {
    // 无法访问 localStorage 时使用首个图库。
  }
  const initial = roots.find((r) => r.id === saved) ?? roots[0] ?? null
  if (initial) {
    await setActive(initial.id)
  }
  library.booted = true
}

export async function refreshRoots(): Promise<void> {
  const seq = ++rootsSeq
  const roots = await api.listRoots()
  // 慢盘上的旧检测不能覆盖较新的检测或已确认的增删。
  if (seq !== rootsSeq) return
  await applyRoots(roots)
}

async function applyRoots(roots: RootInfo[]): Promise<void> {
  const previous = activeRoot.value
  const previousRoots = library.roots
  library.roots = roots
  const current = activeRoot.value
  if (library.activeRootId !== null && !current) {
    // 当前文件夹已被移除
    await setActive(roots[0]?.id ?? null)
  } else if (current && previous && previous.available !== current.available) {
    // 保留目录、收藏、标签或搜索视图，只替换依赖磁盘的内容。
    if (!current.available || library.view !== 'favorites') {
      void loadFavorites(current.available ? current.id : null)
    }
    await Promise.all([loadFolders(current.id), loadImages()])
  } else if (library.query) {
    // 其他根目录的增减、断开或重连也会改变搜索结果。
    const online = new Set(previousRoots.filter((r) => r.available).map((r) => r.id))
    const available = roots.filter((r) => r.available)
    if (available.length !== online.size || available.some((r) => !online.has(r.id))) {
      await refreshAfterLibraryChange()
    }
  }
}

export async function selectRoot(id: number): Promise<void> {
  if (library.activeRootId === id) return
  await setActive(id)
}

/** 选择子目录（'' 表示整个根目录）；会退出收藏 / 标签 / 搜索视图。 */
export async function selectFolder(folder: string): Promise<void> {
  if (library.view === 'folder' && library.folder === folder && !library.query) return
  resetSearchImmediately()
  library.view = 'folder'
  library.activeTagId = null
  library.activeTagName = ''
  library.folder = folder
  await loadImages()
}

export async function enterFavorites(): Promise<void> {
  if (library.activeRootId === null) return
  resetSearchImmediately()
  library.view = 'favorites'
  library.activeTagId = null
  library.activeTagName = ''
  library.folder = ''
  setItems([])
  await loadImages()
}

export async function enterTag(tagId: number, tagName: string): Promise<void> {
  if (library.activeRootId === null) return
  resetSearchImmediately()
  library.view = 'tag'
  library.activeTagId = tagId
  library.activeTagName = tagName
  library.folder = ''
  setItems([])
  await loadImages()
}

/** 退出收藏 / 标签视图，回到整个根目录的目录视图。 */
export async function exitSpecialView(): Promise<void> {
  if (library.view === 'folder') return
  library.view = 'folder'
  library.activeTagId = null
  library.activeTagName = ''
  setItems([])
  await loadImages()
}

export async function addFolder(path: string): Promise<RootInfo> {
  const root = await api.addRoot(path)
  // 登记结果已含该图库的统计。无需再次遍历所有磁盘才能启动首次扫描。
  rootsSeq++
  library.roots = [...library.roots.filter((item) => item.id !== root.id), root]
    .sort((a, b) => a.addedAt - b.addedAt || a.id - b.id)
  await selectRoot(root.id)
  return root
}

export async function removeRoot(rootId: number, deleteCache: boolean): Promise<void> {
  let cleanupError: unknown = null
  try {
    await api.removeRoot(rootId, deleteCache)
  } catch (err) {
    const code = (err as BackendError | null)?.code
    // 仅这两种错误明确表示后台已移除登记，但未能清理缓存。
    if (code !== 'storageUnavailable' && code !== 'cacheCleanupFailed') {
      await refreshRoots().catch(() => {}) // 无法核对时保留现有列表和原始错误。
      throw err
    }
    cleanupError = err
  }
  rootsSeq++
  await applyRoots(library.roots.filter((r) => r.id !== rootId))
  if (cleanupError !== null) throw cleanupError
}

/**
 * 应用搜索：输入框即时回显，按回车才生效（对齐 image_browser）。
 * 搜索为跨根目录文件名匹配，支持 `*` / `?` 通配符；若当前在收藏/标签视图则切回目录视图。
 */
export function applySearch(): void {
  const next = searchText.value.trim()
  if (library.searchMode === 'semantic') {
    if (next === '') return
    // 同一查询重复回车可重新读取本地覆盖/排序；查询向量命中内存缓存时不会再次发送远端请求。
    if (next === library.query && !library.semanticError && library.semanticQueried) {
      void loadImages()
      return
    }
  } else if (next === library.query) {
    return
  }
  library.query = next
  resetSemanticState()
  if (next !== '' && library.view !== 'folder') {
    library.view = 'folder'
    library.activeTagId = null
    library.activeTagName = ''
  }
  void loadImages()
}

/** 清空搜索并退出搜索视图。 */
export function clearSearch(): void {
  searchText.value = ''
  resetSemanticState()
  if (library.query !== '') {
    library.query = ''
    void loadImages()
  }
}

/** 切换搜索模式：同一查询词切换模式后立即重新搜索。 */
export function setSearchMode(mode: SearchMode): void {
  if (library.searchMode === mode) return
  library.searchMode = mode
  resetSemanticState()
  if (library.query !== '') {
    void loadImages()
  }
}

/** 语义配置被禁用：退出语义模式并清除语义结果状态。 */
export function disableSemanticSearch(): void {
  resetSemanticState()
  if (library.searchMode === 'semantic') {
    library.searchMode = 'keyword'
    if (library.query !== '') void loadImages()
  }
}

/** 删除或切换激活配置后刷新语义搜索（由协调层调用）。 */
export function refreshSemanticSearch(): void {
  resetSemanticErrorOnly()
  if (library.searchMode === 'semantic' && library.query !== '') {
    void loadImages()
  }
}

function resetSemanticErrorOnly(): void {
  library.semanticError = null
}

/**
 * Rerank the current backend-issued semantic search snapshot. The recall order
 * is kept intact on failure; stale responses are discarded by generation.
 */
export async function rerankCurrent(): Promise<void> {
  const searchId = library.semanticSearchId
  const query = library.query
  if (
    !searchId ||
    library.searchMode !== 'semantic' ||
    query === '' ||
    library.semanticRerankLoading
  ) {
    return
  }
  const seq = loadSeq
  library.semanticRerankLoading = true
  library.semanticRerankError = null
  try {
    const result = await api.rerankSemantic(searchId)
    if (
      seq !== loadSeq ||
      library.searchMode !== 'semantic' ||
      library.query !== query ||
      library.semanticSearchId !== searchId
    ) {
      return
    }
    setItems(result.items)
    library.semanticReranked = true
    library.semanticRerankedCount = result.rerankedCount
    library.semanticRerankProfileName = result.rerankProfileName
  } catch (err) {
    if (
      seq !== loadSeq ||
      library.searchMode !== 'semantic' ||
      library.query !== query ||
      library.semanticSearchId !== searchId
    ) {
      return
    }
    library.semanticRerankError = err as BackendError
  } finally {
    if (seq === loadSeq) library.semanticRerankLoading = false
  }
}

/** 索引事件只更新覆盖统计，不自动重发远端查询或精排。 */
export function updateSemanticCoverage(coverage: SemanticCoverage | null): void {
  if (library.searchMode === 'semantic' && library.semanticQueried) {
    library.semanticCoverage = coverage
  }
}

/** 标记当前语义结果因索引变化而过期，等待用户主动重新搜索。 */
export function markSemanticStale(): void {
  if (library.searchMode === 'semantic' && library.semanticQueried) {
    library.semanticStale = true
  }
}

// 短时间内的多次库变更通知合并为一次刷新，避免重复拉取全量图片列表与目录树。
const pendingChangeRoots = new Set<number>()
let changeTimer: number | null = null
let changeChain: Promise<void> = Promise.resolve()

function scheduleLibraryFlush(): Promise<void> {
  if (changeTimer !== null) {
    window.clearTimeout(changeTimer)
    changeTimer = null
  }
  if (pendingChangeRoots.size === 0) return changeChain
  const roots = [...pendingChangeRoots]
  pendingChangeRoots.clear()
  changeChain = changeChain
    .then(() => flushLibraryChanged(roots))
    .catch((err) => {
      console.error('刷新图库失败', err)
    })
  return changeChain
}

/** 后端缓存索引发生变化（任务结束等）时刷新侧栏与当前列表。 */
export function onLibraryChanged(rootId: number): void {
  pendingChangeRoots.add(rootId)
  if (changeTimer !== null) return
  changeTimer = window.setTimeout(() => {
    changeTimer = null
    void scheduleLibraryFlush()
  }, 120)
}

/** 立即执行尚未触发的库刷新，并等待所有已排队刷新完成（任务收尾关闭遮罩前调用）。 */
export function flushLibraryChanges(): Promise<void> {
  return scheduleLibraryFlush()
}

async function flushLibraryChanged(rootIds: number[]): Promise<void> {
  await refreshRoots()
  const activeId = library.activeRootId
  if (activeId !== null && rootIds.includes(activeId)) {
    await Promise.all([loadFolders(activeId), loadTags(activeId)])
    if (library.activeRootId !== activeId) return
    if (library.view === 'tag' && library.activeTagId !== null) {
      const tag = tagState.tags.find((t) => t.id === library.activeTagId)
      if (tag) library.activeTagName = tag.name
      else {
        library.view = 'folder'
        library.activeTagId = null
        library.activeTagName = ''
      }
    }
    await refreshAfterLibraryChange()
  } else if (library.query) {
    // 搜索覆盖所有根目录，其他根的索引变化也会改变结果。
    await refreshAfterLibraryChange()
  }
}
