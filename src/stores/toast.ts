import { ElMessage } from 'element-plus'

import { pushNotice, type NoticeKind } from './notifications'

export type ToastKind = NoticeKind

export function errorText(err: unknown): string {
  if (typeof err === 'string') return err
  if (err instanceof Error) return err.message
  try {
    return JSON.stringify(err)
  } catch {
    return String(err)
  }
}

function push(kind: ToastKind, message: string, duration: number): void {
  pushNotice(kind, message)
  ElMessage({
    type: kind === 'error' ? 'error' : kind === 'success' ? 'success' : 'info',
    message,
    duration,
    showClose: true,
    grouping: true,
  })
}

export const toast = {
  success(message: string): void {
    push('success', message, 3000)
  },
  info(message: string): void {
    push('info', message, 3600)
  },
  error(err: unknown): void {
    push('error', errorText(err), 6000)
  },
}
