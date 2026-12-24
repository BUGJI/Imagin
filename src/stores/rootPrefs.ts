import { computed } from 'vue'

import type { RootInfo } from '../api/types'
import type { SettingValue } from '../types/settings'
import { job } from './job'
import { library } from './library'
import { useSetting } from './settings'

export type RootSortMode = SettingValue<'rootSortMode'>

const rootOrderSetting = useSetting('rootOrder')
const rootPinnedSetting = useSetting('rootPinned')
const rootAliasesSetting = useSetting('rootAliases')
const rootRecentSetting = useSetting('rootRecent')

export const folderSectionVisible = useSetting('folderSectionVisible')
export const folderSectionMode = useSetting('folderSectionMode')
export const folderAutoCollapseCount = useSetting('folderAutoCollapseCount')
export const rootSortMode = useSetting('rootSortMode')

function asPathList(value: unknown): string[] {
  if (!Array.isArray(value)) return []
  return value.filter((item): item is string => typeof item === 'string' && item !== '')
}

function asAliasMap(value: unknown): Record<string, string> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return {}
  const result: Record<string, string> = {}
  for (const [path, alias] of Object.entries(value as Record<string, unknown>)) {
    if (path && typeof alias === 'string' && alias.trim()) result[path] = alias.trim()
  }
  return result
}

const rootOrder = computed<string[]>({
  get: () => asPathList(rootOrderSetting.value),
  set: (value) => {
    rootOrderSetting.value = value
  },
})

const rootPinned = computed<Set<string>>(() => new Set(asPathList(rootPinnedSetting.value)))

const rootRecent = computed<string[]>(() => asPathList(rootRecentSetting.value))

const rootAliases = computed<Record<string, string>>(() => asAliasMap(rootAliasesSetting.value))

const collator = new Intl.Collator('zh-Hans-CN', { numeric: true, sensitivity: 'base' })

/** 文件夹在界面中的显示名：优先使用应用内别名，否则使用磁盘文件夹名 */
export function rootDisplayName(root: RootInfo): string {
  return rootAliases.value[root.path] ?? root.name
}

export function rootAliasOf(path: string): string {
  return rootAliases.value[path] ?? ''
}

/** 设置别名；传空字符串恢复原名称 */
export function setRootAlias(path: string, alias: string): void {
  const trimmed = alias.trim()
  const next = { ...rootAliases.value }
  if (trimmed) next[path] = trimmed
  else delete next[path]
  rootAliasesSetting.value = next
}

export function isRootPinned(path: string): boolean {
  return rootPinned.value.has(path)
}

/** 切换置顶状态，返回切换后的状态 */
export function toggleRootPinned(path: string): boolean {
  const next = new Set(rootPinned.value)
  let pinned: boolean
  if (next.has(path)) {
    next.delete(path)
    pinned = false
  } else {
    next.add(path)
    pinned = true
  }
  rootPinnedSetting.value = [...next]
  return pinned
}

/** 记录一次文件夹访问（用于“按最近访问”排序） */
export function touchRecentRoot(path: string): void {
  const list = rootRecent.value
  if (list[0] === path) return
  const next = [path, ...list.filter((item) => item !== path)].slice(0, 30)
  rootRecentSetting.value = next
}

/** 显示名重复的文件夹路径集合（重名时在侧栏次级文字中补充简短路径） */
export function duplicateRootPaths(roots: RootInfo[]): Set<string> {
  const counts = new Map<string, number>()
  for (const root of roots) {
    const key = rootDisplayName(root).toLocaleLowerCase()
    counts.set(key, (counts.get(key) ?? 0) + 1)
  }
  const duplicates = new Set<string>()
  for (const root of roots) {
    const key = rootDisplayName(root).toLocaleLowerCase()
    if ((counts.get(key) ?? 0) > 1) duplicates.add(root.path)
  }
  return duplicates
}

/** 路径末尾两段（如 `…\\Pictures\\Photos`），用于区分重名文件夹 */
export function shortRootPath(path: string): string {
  const parts = path.split(/[\\/]+/).filter(Boolean)
  if (parts.length <= 2) return path
  const sep = path.includes('\\') ? '\\' : '/'
  return `…${sep}${parts.slice(-2).join(sep)}`
}

/** 手动排序基准顺序：保存的顺序（过滤已移除的） + 新添加的按添加时间追加 */
function manualOrderedPaths(roots: RootInfo[]): string[] {
  const known = new Set(roots.map((root) => root.path))
  const order: string[] = []
  const seen = new Set<string>()
  for (const path of rootOrder.value) {
    if (known.has(path) && !seen.has(path)) {
      order.push(path)
      seen.add(path)
    }
  }
  const rest = roots
    .filter((root) => !seen.has(root.path))
    .sort((a, b) => a.addedAt - b.addedAt || a.id - b.id)
  for (const root of rest) order.push(root.path)
  return order
}

/** 根据当前排序设置返回排序后的根目录列表（置顶始终在最前） */
export function orderRoots(roots: RootInfo[]): RootInfo[] {
  const byPath = new Map(roots.map((root) => [root.path, root]))
  let ordered: RootInfo[]
  switch (rootSortMode.value) {
    case 'name':
      ordered = [...roots].sort(
        (a, b) =>
          collator.compare(rootDisplayName(a), rootDisplayName(b)) ||
          a.addedAt - b.addedAt ||
          a.id - b.id,
      )
      break
    case 'imageCount':
      ordered = [...roots].sort(
        (a, b) =>
          b.imageCount - a.imageCount ||
          collator.compare(rootDisplayName(a), rootDisplayName(b)),
      )
      break
    case 'recent': {
      const index = new Map(rootRecent.value.map((path, i) => [path, i]))
      ordered = [...roots].sort((a, b) => {
        const ia = index.get(a.path) ?? Number.POSITIVE_INFINITY
        const ib = index.get(b.path) ?? Number.POSITIVE_INFINITY
        if (ia !== ib) return ia - ib
        return a.addedAt - b.addedAt || a.id - b.id
      })
      break
    }
    case 'addedAt':
      ordered = [...roots].sort((a, b) => a.addedAt - b.addedAt || a.id - b.id)
      break
    case 'manual':
    default:
      ordered = manualOrderedPaths(roots)
        .map((path) => byPath.get(path))
        .filter((root): root is RootInfo => root !== undefined)
  }
  const pinned = rootPinned.value
  return [
    ...ordered.filter((root) => pinned.has(root.path)),
    ...ordered.filter((root) => !pinned.has(root.path)),
  ]
}

/** 当前排序 / 置顶 / 别名 / 最近访问配置下的根目录显示顺序 */
export const sortedRoots = computed(() => orderRoots(library.roots))

/** 手动排序模式下，root 是否能在 direction 方向上移动（不会越过另一置顶分组） */
export function canMoveRoot(root: RootInfo, direction: -1 | 1, roots: RootInfo[]): boolean {
  if (rootSortMode.value !== 'manual') return false
  const order = manualOrderedPaths(roots)
  const index = order.indexOf(root.path)
  if (index < 0) return false
  const pinned = rootPinned.value
  const sameGroup = pinned.has(root.path)
  for (let i = index + direction; i >= 0 && i < order.length; i += direction) {
    if (pinned.has(order[i]!) === sameGroup) return true
  }
  return false
}

/** 手动排序模式下将 root 上移 / 下移一位（同置顶分组内） */
export function moveRootByStep(root: RootInfo, direction: -1 | 1, roots: RootInfo[]): void {
  if (rootSortMode.value !== 'manual') return
  const order = manualOrderedPaths(roots)
  const index = order.indexOf(root.path)
  if (index < 0) return
  const pinned = rootPinned.value
  const sameGroup = pinned.has(root.path)
  let target = -1
  for (let i = index + direction; i >= 0 && i < order.length; i += direction) {
    if (pinned.has(order[i]!) === sameGroup) {
      target = i
      break
    }
  }
  if (target < 0) return
  ;[order[index], order[target]] = [order[target]!, order[index]!]
  rootOrder.value = order
}

/** 拖拽能否落到目标文件夹上（仅手动排序且同置顶分组） */
export function canDropRootOn(dragPath: string, targetPath: string, roots: RootInfo[]): boolean {
  if (rootSortMode.value !== 'manual' || dragPath === targetPath) return false
  const pinned = rootPinned.value
  if (pinned.has(dragPath) !== pinned.has(targetPath)) return false
  return roots.some((root) => root.path === dragPath) && roots.some((root) => root.path === targetPath)
}

/** 手动排序模式下把 dragPath 移到 targetPath 前 / 后 */
export function moveRootRelative(
  dragPath: string,
  targetPath: string,
  position: 'before' | 'after',
  roots: RootInfo[],
): void {
  if (!canDropRootOn(dragPath, targetPath, roots)) return
  const order = manualOrderedPaths(roots)
  const from = order.indexOf(dragPath)
  if (from < 0) return
  order.splice(from, 1)
  const targetIndex = order.indexOf(targetPath)
  if (targetIndex < 0) return
  order.splice(position === 'before' ? targetIndex : targetIndex + 1, 0, dragPath)
  rootOrder.value = order
}

/** 根目录缓存进度百分比（生成阶段在已缓存基数上叠加本次任务成功数） */
export function cachePercentForRoot(root: RootInfo): number {
  if (root.imageCount <= 0) return 0
  const progress = job.running?.rootId === root.id ? job.progress : null
  const extra = progress?.phase === 'thumb' ? progress.succeeded : 0
  return Math.min(100, Math.round(((root.thumbCount + extra) / root.imageCount) * 100))
}
