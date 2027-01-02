import type { EmbeddingProfile, RerankProfile } from '../../../api/types'
import { t } from '../../../i18n'
import { isLocalProfile, localPackForProfile } from '../../../stores/embedding'

export function embeddingOriginLabel(profile: EmbeddingProfile): string {
  if (isLocalProfile(profile)) {
    const pack = localPackForProfile(profile)
    return pack?.displayName ?? profile.config.localPack?.displayName ?? t('embedding.local')
  }
  try {
    return new URL(profile.config.template.request.url).origin
  } catch {
    return profile.config.template.request.url
  }
}

export function rerankOriginLabel(profile: RerankProfile): string {
  try {
    return new URL(profile.config.template.request.url).origin
  } catch {
    return profile.config.template.request.url
  }
}

/** 模型配置列表的单行视图模型，嵌入与精排配置共用 */
export interface ProfileStatusBadge {
  text: string
  tone: 'ok' | 'warn'
}

export interface ProfileListRow {
  id: string
  name: string
  meta: string
  current: boolean
  statusBadge: ProfileStatusBadge | null
  details: string[]
  showKey: boolean
  hasKey: boolean
  testDisabled: boolean
  testLoading: boolean
  testResult: string
  testResultOk: boolean
}

export type ModelProfileKind = 'embedding' | 'rerank'

export interface KeyDialogTarget {
  kind: ModelProfileKind
  profileId: string
  profileName: string
  hasKey: boolean
}
