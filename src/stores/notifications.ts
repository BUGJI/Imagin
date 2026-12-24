import { reactive } from 'vue'

export type NoticeKind = 'success' | 'info' | 'error'

export interface NoticeItem {
  id: number
  kind: NoticeKind
  message: string
  time: number
}

const MAX_ITEMS = 60

export const notices = reactive<NoticeItem[]>([])
export const unreadCount = reactive({ value: 0 })
let seq = 0
let panelOpen = false

export function pushNotice(kind: NoticeKind, message: string): void {
  // 相同内容只保留最新一条，避免重复堆积
  const existing = notices.findIndex((n) => n.message === message && n.kind === kind)
  if (existing >= 0) notices.splice(existing, 1)
  notices.unshift({ id: ++seq, kind, message, time: Date.now() })
  if (notices.length > MAX_ITEMS) notices.splice(MAX_ITEMS)
  if (!panelOpen) unreadCount.value++
}

export function setNoticePanelOpen(open: boolean): void {
  panelOpen = open
  if (open) unreadCount.value = 0
}

export function clearNotices(): void {
  notices.splice(0)
  unreadCount.value = 0
}
