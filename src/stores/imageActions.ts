import * as backend from '../api/backend'
import { t } from '../i18n'
import { activeRoot, library } from './library'
import { toast } from './toast'

/** 把相对路径拼成指定根目录下的系统完整路径。 */
export function imageFullPath(rootId: number, rel: string): string {
  const root = library.roots.find((item) => item.id === rootId) ?? activeRoot.value
  const rootPath = (root?.path ?? '').replace(/[\\/]+$/, '')
  const sep = rootPath.includes('\\') ? '\\' : '/'
  return `${rootPath}${sep}${rel.split('/').join(sep)}`
}

async function writeClipboardText(text: string): Promise<void> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text)
      return
    }
  } catch {
    // 回退到 execCommand
  }
  const area = document.createElement('textarea')
  area.value = text
  area.style.position = 'fixed'
  area.style.opacity = '0'
  document.body.appendChild(area)
  area.select()
  const ok = document.execCommand('copy')
  document.body.removeChild(area)
  if (!ok) throw new Error(t('imageActions.copyFailed'))
}

export async function copyImageFile(rootId: number, rel: string): Promise<boolean> {
  try {
    await backend.copyImageFile(rootId, rel)
    toast.success(t('imageActions.copiedFile'))
    return true
  } catch (err) {
    toast.error(err)
    return false
  }
}

export async function copyImageContent(rootId: number, rel: string): Promise<boolean> {
  try {
    await backend.copyImageContent(rootId, rel)
    toast.success(t('imageActions.copiedContent'))
    return true
  } catch (err) {
    toast.error(err)
    return false
  }
}

export async function copyImagePath(rootId: number, rel: string): Promise<boolean> {
  try {
    await writeClipboardText(imageFullPath(rootId, rel))
    toast.success(t('imageActions.copiedPath'))
    return true
  } catch (err) {
    toast.error(err)
    return false
  }
}

export async function revealImage(rootId: number, rel: string): Promise<boolean> {
  try {
    await backend.revealImage(rootId, rel)
    return true
  } catch (err) {
    toast.error(err)
    return false
  }
}
