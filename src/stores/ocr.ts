import { computed, ref } from 'vue'

import * as api from '../api/backend'
import type { OcrModel } from '../api/types'
import { t } from '../i18n'
import { library, reloadCurrentView } from './library'
import { useSetting } from './settings'
import { toast } from './toast'

export function refreshOcrSearch(): void {
  if (library.query && library.view === 'folder') void reloadCurrentView()
}

export const ocrEnabled = useSetting('ocrEnabled', { onSaved: refreshOcrSearch })
export const ocrAuto = useSetting('ocrAutoAfterUpdate')
export const savedThreshold = ref<number | null>(null)
export const ocrConfidence = useSetting('ocrMinConfidence', {
  onSaved: (value) => { savedThreshold.value = value },
})
export const ocrThreads = useSetting('ocrThreads', { debounce: 0 })
export const model = ref<OcrModel | null>(null)
export const changingModel = ref(false)
export const downloadPercent = computed(() => model.value?.total
  ? Math.floor(100 * model.value.downloaded / model.value.total) : 0)

let generation = 0
export async function refreshModel(): Promise<void> {
  const id = ++generation
  const status = await api.ocrModel()
  if (id === generation) model.value = status
}

// Progress belongs to the download, not the lifetime of the settings dialog.
export async function changeModel(install: boolean): Promise<void> {
  if (changingModel.value) return
  changingModel.value = true
  const timer = install ? window.setInterval(() => {
    void refreshModel().catch(() => {})
  }, 250) : undefined
  try {
    if (install) await api.installOcr()
    else await api.removeOcr()
    toast.success(t(install ? 'ocr.downloaded' : 'ocr.removed'))
  } catch (err) {
    if ((err as { code?: string })?.code === 'ocrCancelled') toast.info(t('errors.ocrCancelled'))
    else toast.error(err)
  } finally {
    window.clearInterval(timer)
    changingModel.value = false
    await refreshModel().catch(toast.error)
  }
}
