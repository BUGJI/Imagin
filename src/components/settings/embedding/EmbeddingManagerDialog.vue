<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { ElMessageBox } from 'element-plus'
import { ArrowLeft, KeyRound, MoreHorizontal, Plus } from 'lucide-vue-next'

import type { EmbeddingProfile, RerankProfile } from '../../../api/types'
import { t } from '../../../i18n'
import {
  clearApiKey,
  clearRerankApiKey,
  deleteProfile,
  deleteRerankProfile,
  embedding,
  embeddingProfileId,
  isLocalProfile,
  localPackForProfile,
  notifySessionOnlyKey,
  refreshAll,
  rerankEnabled,
  rerankProfileId,
  setActiveProfile,
  setApiKey,
  setRerankApiKey,
  testProfile,
  testRerankProfile,
} from '../../../stores/embedding'
import { errorText, toast } from '../../../stores/toast'
import AddModelChooser from './AddModelChooser.vue'
import EmbeddingEditorForm from './EmbeddingEditorForm.vue'
import RerankEditorForm from './RerankEditorForm.vue'
import {
  embeddingOriginLabel,
  rerankOriginLabel,
  type KeyDialogTarget,
  type ProfileListRow,
} from './helpers'

type ModelKind = 'embedding' | 'rerank'
type ManagerView = 'detail' | 'add' | 'edit-embedding' | 'edit-rerank'

const props = withDefaults(
  defineProps<{
    modelValue: boolean
    tab?: ModelKind
    start?: 'list' | 'add' | 'key'
  }>(),
  { tab: 'embedding', start: 'list' },
)
const emit = defineEmits<{
  (e: 'update:modelValue', value: boolean): void
}>()

const open = computed({
  get: () => props.modelValue,
  set: (value: boolean) => emit('update:modelValue', value),
})

const profiles = computed<EmbeddingProfile[]>(() => embedding.catalog?.profiles ?? [])
const rerankProfileList = computed<RerankProfile[]>(() => embedding.catalog?.rerankProfiles ?? [])

const selectionKind = ref<ModelKind>('embedding')
const selectedId = ref<string | null>(null)
const view = ref<ManagerView>('detail')
const editingProfile = ref<EmbeddingProfile | null>(null)
const editingRerankProfile = ref<RerankProfile | null>(null)
const editorDirty = ref(false)

const testBusy = reactive<Record<string, boolean>>({})
const rerankTestBusy = reactive<Record<string, boolean>>({})
const testResults = reactive<Record<string, { text: string; ok: boolean }>>({})
const rerankTestResults = reactive<Record<string, { text: string; ok: boolean }>>({})

const keyTarget = ref<KeyDialogTarget | null>(null)
const keyValue = ref('')
const keyBusy = ref(false)

function coverageSummaryFor(profileId: string): string | null {
  if (!embedding.stats || embedding.stats.profileId !== profileId) return null
  const roots = embedding.stats.roots.filter((item) => item.available)
  const usable = roots.reduce((sum, item) => sum + item.usable, 0)
  const total = roots.reduce((sum, item) => sum + item.total, 0)
  const old = embedding.stats.roots.reduce((sum, item) => sum + item.oldSpaces.length, 0)
  const summary = t('embedding.coverageSummary', { roots: roots.length, usable, total })
  return old > 0 ? `${summary} · ${t('embedding.oldSpacesCount', { count: old })}` : summary
}

const embeddingRows = computed<ProfileListRow[]>(() =>
  profiles.value.map((profile) => {
    const local = isLocalProfile(profile)
    const current = profile.id === embeddingProfileId.value
    const pack = local ? localPackForProfile(profile) : null
    const details: string[] = []
    if (current) {
      const summary = coverageSummaryFor(profile.id)
      if (summary) details.push(summary)
    }
    if (local && !pack) details.push(t('embedding.localPackMissing'))
    const result = testResults[profile.id]
    const meta = local
      ? pack
        ? `${t('embedding.local')} · v${pack.version} · ${t('embedding.dimShort', { dim: pack.dim })} · ${t('embedding.revisionShort', { revision: profile.revision })}`
        : `${t('embedding.local')} · ${profile.config.model} · ${t('embedding.revisionShort', { revision: profile.revision })}`
      : `${t('embedding.remote')} · ${profile.config.model} · ${embeddingOriginLabel(profile)} · ${t('embedding.revisionShort', { revision: profile.revision })}`
    return {
      id: profile.id,
      name: profile.name,
      meta,
      current,
      statusBadge: local
        ? {
            text: pack?.installed ? t('embedding.installed') : t('embedding.notInstalled'),
            tone: pack?.installed ? 'ok' : 'warn',
          }
        : null,
      details,
      showKey: !local,
      hasKey: profile.hasApiKey,
      testDisabled: local ? !pack?.installed : !profile.hasApiKey,
      testLoading: !!testBusy[profile.id],
      testResult: result?.text ?? '',
      testResultOk: result?.ok ?? true,
    }
  }),
)

const rerankRows = computed<ProfileListRow[]>(() =>
  rerankProfileList.value.map((profile) => {
    const current = profile.id === rerankProfileId.value
    const result = rerankTestResults[profile.id]
    return {
      id: profile.id,
      name: profile.name,
      meta: `${profile.config.model} · ${rerankOriginLabel(profile)} · ${t('embedding.revisionShort', { revision: profile.revision })}`,
      current,
      statusBadge: null,
      details: [],
      showKey: true,
      hasKey: profile.hasApiKey,
      testDisabled: !profile.hasApiKey,
      testLoading: !!rerankTestBusy[profile.id],
      testResult: result?.text ?? '',
      testResultOk: result?.ok ?? true,
    }
  }),
)

const selectedEmbeddingRow = computed<ProfileListRow | null>(
  () =>
    selectionKind.value === 'embedding'
      ? (embeddingRows.value.find((row) => row.id === selectedId.value) ?? null)
      : null,
)
const selectedRerankRow = computed<ProfileListRow | null>(
  () =>
    selectionKind.value === 'rerank'
      ? (rerankRows.value.find((row) => row.id === selectedId.value) ?? null)
      : null,
)
const selectedEmbeddingProfile = computed<EmbeddingProfile | null>(
  () => profiles.value.find((profile) => profile.id === selectedId.value) ?? null,
)
const selectedRerankProfile = computed<RerankProfile | null>(
  () => rerankProfileList.value.find((profile) => profile.id === selectedId.value) ?? null,
)
const selectedRow = computed<ProfileListRow | null>(
  () => selectedEmbeddingRow.value ?? selectedRerankRow.value,
)
const keyEditing = computed(
  () => !!keyTarget.value && keyTarget.value.profileId === selectedId.value,
)

function selectDefault(kind: ModelKind): void {
  const rows = kind === 'rerank' ? rerankRows.value : embeddingRows.value
  const active =
    kind === 'rerank'
      ? rows.find((row) => row.id === rerankProfileId.value)
      : rows.find((row) => row.id === embeddingProfileId.value)
  selectedId.value = (active ?? rows[0])?.id ?? null
}

async function confirmDiscard(): Promise<boolean> {
  if (view.value !== 'edit-embedding' && view.value !== 'edit-rerank') return true
  if (!editorDirty.value) return true
  try {
    await ElMessageBox.confirm(t('embedding.discardChangesHint'), t('embedding.discardChangesTitle'), {
      confirmButtonText: t('embedding.discardChangesConfirm'),
      cancelButtonText: t('common.cancel'),
      type: 'warning',
    })
    return true
  } catch {
    return false
  }
}

function initOpen(): void {
  keyTarget.value = null
  keyValue.value = ''
  editingProfile.value = null
  editingRerankProfile.value = null
  editorDirty.value = false
  const kind: ModelKind = props.tab === 'rerank' && rerankEnabled.value ? 'rerank' : 'embedding'
  selectionKind.value = kind
  if (props.start === 'add') {
    view.value = 'add'
    selectDefault(kind)
  } else {
    selectDefault(kind)
    view.value = 'detail'
    if (props.start === 'key' && kind === 'embedding') {
      const profile = selectedEmbeddingProfile.value
      if (profile && !isLocalProfile(profile)) {
        startKeyEdit('embedding', {
          id: profile.id,
          name: profile.name,
          hasKey: profile.hasApiKey,
        })
      }
    }
  }
  void refreshAll()
    .then(() => {
      if (!open.value) return
      const rows = selectionKind.value === 'rerank' ? rerankRows.value : embeddingRows.value
      if (!selectedId.value || !rows.some((row) => row.id === selectedId.value)) {
        selectDefault(selectionKind.value)
      }
      if (props.start === 'key' && view.value === 'detail' && !keyTarget.value) {
        const profile = selectedEmbeddingProfile.value
        if (profile && !isLocalProfile(profile)) {
          startKeyEdit('embedding', {
            id: profile.id,
            name: profile.name,
            hasKey: profile.hasApiKey,
          })
        }
      }
    })
    .catch((err) => {
      toast.error(err)
    })
}

watch(
  () => [props.modelValue, props.tab, props.start] as const,
  ([value]) => {
    if (value) initOpen()
  },
)

async function switchKind(kind: ModelKind): Promise<void> {
  if (selectionKind.value === kind && view.value === 'detail') return
  if (!(await confirmDiscard())) return
  selectionKind.value = kind
  selectDefault(kind)
  view.value = 'detail'
  keyTarget.value = null
  keyValue.value = ''
  editorDirty.value = false
}

async function selectRow(kind: ModelKind, id: string): Promise<void> {
  if (!(await confirmDiscard())) return
  selectionKind.value = kind
  selectedId.value = id
  view.value = 'detail'
  keyTarget.value = null
  keyValue.value = ''
  editorDirty.value = false
}

async function startAdd(kind: ModelKind): Promise<void> {
  if (!(await confirmDiscard())) return
  selectionKind.value = kind
  view.value = 'add'
  keyTarget.value = null
  editorDirty.value = false
}

function backFromAdd(): void {
  view.value = 'detail'
  keyTarget.value = null
  keyValue.value = ''
}

function startNewEmbedding(): void {
  editingProfile.value = null
  editorDirty.value = false
  view.value = 'edit-embedding'
}

function startNewRerank(): void {
  editingRerankProfile.value = null
  editorDirty.value = false
  view.value = 'edit-rerank'
}

function startEditEmbedding(): void {
  editingProfile.value = selectedEmbeddingProfile.value
  editorDirty.value = false
  view.value = 'edit-embedding'
}

function startEditRerank(): void {
  editingRerankProfile.value = selectedRerankProfile.value
  editorDirty.value = false
  view.value = 'edit-rerank'
}

async function backFromEditor(): Promise<void> {
  if (!(await confirmDiscard())) return
  editingProfile.value = null
  editingRerankProfile.value = null
  editorDirty.value = false
  view.value = 'detail'
}

async function handleBeforeClose(done: () => void): Promise<void> {
  if (await confirmDiscard()) {
    editorDirty.value = false
    done()
  }
}

function onDetailCommand(command: string | number | object): void {
  if (command !== 'delete' || !selectedRow.value) return
  if (selectionKind.value === 'embedding') void handleEmbeddingDelete(selectedRow.value.id)
  else void handleRerankDelete(selectedRow.value.id)
}

function onEmbeddingSaved(id: string): void {
  selectionKind.value = 'embedding'
  selectedId.value = id
  editingProfile.value = null
  editorDirty.value = false
  view.value = 'detail'
}

function onRerankSaved(id: string): void {
  selectionKind.value = 'rerank'
  selectedId.value = id
  editingRerankProfile.value = null
  editorDirty.value = false
  view.value = 'detail'
}

function onChooserSaved(target: { kind: ModelKind; id: string }): void {
  if (target.kind === 'rerank') onRerankSaved(target.id)
  else onEmbeddingSaved(target.id)
}

function startKeyEdit(
  kind: ModelKind,
  target: { id: string; name: string; hasKey: boolean },
): void {
  keyTarget.value = {
    kind,
    profileId: target.id,
    profileName: target.name,
    hasKey: target.hasKey,
  }
  keyValue.value = ''
}

function cancelKeyEdit(): void {
  keyTarget.value = null
  keyValue.value = ''
}

async function saveKey(): Promise<void> {
  const target = keyTarget.value
  const value = keyValue.value.trim()
  if (!target || !value || keyBusy.value) return
  keyBusy.value = true
  try {
    const persisted =
      target.kind === 'embedding'
        ? await setApiKey(target.profileId, value)
        : await setRerankApiKey(target.profileId, value)
    if (persisted) toast.success(t('embedding.keySaved'))
    else notifySessionOnlyKey()
    keyTarget.value = null
    keyValue.value = ''
  } catch (err) {
    toast.error(err)
  } finally {
    keyBusy.value = false
  }
}

async function clearKey(): Promise<void> {
  const target = keyTarget.value
  if (!target || keyBusy.value) return
  keyBusy.value = true
  try {
    if (target.kind === 'embedding') await clearApiKey(target.profileId)
    else await clearRerankApiKey(target.profileId)
    toast.success(t('embedding.keyCleared'))
    keyTarget.value = null
    keyValue.value = ''
  } catch (err) {
    toast.error(err)
  } finally {
    keyBusy.value = false
  }
}

async function runEmbeddingTest(profile: EmbeddingProfile): Promise<void> {
  if (testBusy[profile.id]) return
  testBusy[profile.id] = true
  delete testResults[profile.id]
  try {
    const result = await testProfile({ id: profile.id, name: profile.name, config: profile.config })
    const text = t('embedding.testOk', {
      dim: result.dim,
      image: result.imageMs,
      text: result.textMs,
    })
    testResults[profile.id] = { text, ok: true }
    toast.success(text)
  } catch (err) {
    testResults[profile.id] = { text: errorText(err), ok: false }
    toast.error(err)
  } finally {
    testBusy[profile.id] = false
  }
}

function handleEmbeddingTest(id: string): void {
  const profile = profiles.value.find((item) => item.id === id)
  if (profile) void runEmbeddingTest(profile)
}

function handleEmbeddingSetCurrent(id: string): void {
  void setActiveProfile(id).catch(toast.error)
}

async function handleEmbeddingDelete(id: string): Promise<void> {
  const profile = profiles.value.find((item) => item.id === id)
  if (!profile) return
  try {
    await ElMessageBox.confirm(
      t('embedding.deleteHint', { name: profile.name }),
      t('embedding.deleteProfile'),
      {
        confirmButtonText: t('common.delete'),
        cancelButtonText: t('common.cancel'),
        confirmButtonClass: 'el-button--danger',
        type: 'warning',
      },
    )
  } catch {
    return
  }
  const nextId = embeddingRows.value.find((row) => row.id !== id)?.id ?? null
  try {
    await deleteProfile(profile.id)
    toast.success(t('embedding.profileDeleted', { name: profile.name }))
    if (selectedId.value === id) selectedId.value = nextId
  } catch (err) {
    toast.error(err)
  }
}

async function runRerankTest(profile: RerankProfile): Promise<void> {
  if (rerankTestBusy[profile.id]) return
  rerankTestBusy[profile.id] = true
  delete rerankTestResults[profile.id]
  try {
    const result = await testRerankProfile({
      id: profile.id,
      name: profile.name,
      config: profile.config,
    })
    const text = t('embedding.rerankTestOk', { count: result.count, ms: result.ms })
    rerankTestResults[profile.id] = { text, ok: true }
    toast.success(text)
  } catch (err) {
    rerankTestResults[profile.id] = { text: errorText(err), ok: false }
    toast.error(err)
  } finally {
    rerankTestBusy[profile.id] = false
  }
}

function handleRerankTest(id: string): void {
  const profile = rerankProfileList.value.find((item) => item.id === id)
  if (profile) void runRerankTest(profile)
}

function handleRerankSetCurrent(id: string): void {
  rerankProfileId.value = id
}

async function handleRerankDelete(id: string): Promise<void> {
  const profile = rerankProfileList.value.find((item) => item.id === id)
  if (!profile) return
  try {
    await ElMessageBox.confirm(
      t('embedding.rerankDeleteHint', { name: profile.name }),
      t('embedding.deleteRerankProfile'),
      {
        confirmButtonText: t('common.delete'),
        cancelButtonText: t('common.cancel'),
        confirmButtonClass: 'el-button--danger',
        type: 'warning',
      },
    )
  } catch {
    return
  }
  const nextId = rerankRows.value.find((row) => row.id !== id)?.id ?? null
  try {
    await deleteRerankProfile(profile.id)
    toast.success(t('embedding.rerankProfileDeleted', { name: profile.name }))
    if (selectedId.value === id) selectedId.value = nextId
  } catch (err) {
    toast.error(err)
  }
}

function onKeyInputEnter(event: Event): void {
  if (event instanceof KeyboardEvent && event.isComposing) return
  void saveKey()
}

function openLocalPackManager(): void {
  void startAdd('embedding')
}
</script>

<template>
  <el-dialog
    v-model="open"
    :title="t('embedding.managerTitle')"
    width="min(1040px, calc(100vw - 48px))"
    top="4vh"
    append-to-body
    class="embedding-manager-dialog"
    :before-close="handleBeforeClose"
  >
    <div class="embedding-manager">
      <aside class="embedding-manager-side">
        <div
          class="embedding-manager-kind-switch"
          role="tablist"
          :aria-label="t('embedding.managerTitle')"
        >
          <button
            type="button"
            role="tab"
            class="embedding-manager-kind-btn"
            :class="{ active: selectionKind === 'embedding' }"
            :aria-selected="selectionKind === 'embedding'"
            @click="switchKind('embedding')"
          >
            <span>{{ t('embedding.kindEmbedding') }}</span>
            <span class="embedding-kind-count">{{ profiles.length }}</span>
          </button>
          <button
            type="button"
            role="tab"
            class="embedding-manager-kind-btn"
            :class="{ active: selectionKind === 'rerank' }"
            :aria-selected="selectionKind === 'rerank'"
            @click="switchKind('rerank')"
          >
            <span>{{ t('embedding.kindRerank') }}</span>
            <span class="embedding-kind-count">{{ rerankProfileList.length }}</span>
          </button>
        </div>

        <div class="embedding-manager-side-scroll">
          <div v-if="selectionKind === 'embedding'" class="embedding-manager-group">
            <div v-if="embeddingRows.length" class="embedding-manager-list">
              <button
                v-for="row in embeddingRows"
                :key="row.id"
                type="button"
                class="embedding-manager-item"
                :class="{ selected: selectionKind === 'embedding' && selectedId === row.id }"
                @click="selectRow('embedding', row.id)"
              >
                <span class="embedding-manager-item-head">
                  <strong>{{ row.name }}</strong>
                  <span v-if="row.current" class="embedding-tag current">
                    {{ t('embedding.current') }}
                  </span>
                  <span
                    v-if="row.statusBadge"
                    class="embedding-tag"
                    :class="{ warn: row.statusBadge.tone === 'warn' }"
                  >
                    {{ row.statusBadge.text }}
                  </span>
                </span>
                <span class="embedding-manager-item-meta">{{ row.meta }}</span>
                <span
                  v-for="(line, index) in row.details"
                  :key="index"
                  class="embedding-manager-item-detail"
                >
                  {{ line }}
                </span>
              </button>
            </div>
            <div v-else class="settings-desc">{{ t('embedding.noProfiles') }}</div>
          </div>

          <div v-else class="embedding-manager-group">
            <template v-if="rerankEnabled">
              <div v-if="rerankRows.length" class="embedding-manager-list">
                <button
                  v-for="row in rerankRows"
                  :key="row.id"
                  type="button"
                  class="embedding-manager-item"
                  :class="{ selected: selectionKind === 'rerank' && selectedId === row.id }"
                  @click="selectRow('rerank', row.id)"
                >
                  <span class="embedding-manager-item-head">
                    <strong>{{ row.name }}</strong>
                    <span v-if="row.current" class="embedding-tag current">
                      {{ t('embedding.current') }}
                    </span>
                  </span>
                  <span class="embedding-manager-item-meta">{{ row.meta }}</span>
                </button>
              </div>
              <div v-else class="settings-desc">{{ t('embedding.noRerankProfiles') }}</div>
            </template>
            <div v-else class="settings-desc">{{ t('embedding.managerRerankDisabled') }}</div>
          </div>

          <div v-if="embedding.error" class="embedding-error">
            {{ t('embedding.loadFailed') }}: {{ embedding.error }}
          </div>
        </div>

        <div class="embedding-manager-side-footer">
          <el-button
            class="embedding-add-btn"
            :disabled="selectionKind === 'rerank' && !rerankEnabled"
            @click="startAdd(selectionKind)"
          >
            <Plus :size="14" />&nbsp;{{
              selectionKind === 'rerank'
                ? t('embedding.addRerankConfig')
                : t('embedding.addConfig')
            }}
          </el-button>
        </div>
      </aside>

      <section class="embedding-manager-main">
        <template v-if="view === 'add'">
          <div class="embedding-manager-main-head">
            <strong>
              {{
                selectionKind === 'rerank'
                  ? t('embedding.addRerankTitle')
                  : t('embedding.addEmbeddingTitle')
              }}
            </strong>
            <el-button size="small" text @click="backFromAdd">
              <ArrowLeft :size="14" />&nbsp;{{ t('embedding.backToDetail') }}
            </el-button>
          </div>
          <AddModelChooser
            :tab="selectionKind"
            @custom-embedding="startNewEmbedding"
            @custom-rerank="startNewRerank"
            @saved="onChooserSaved"
          />
        </template>

        <template v-else-if="view === 'edit-embedding'">
          <div class="embedding-manager-main-head">
            <strong>
              {{ editingProfile ? t('embedding.editProfile') : t('embedding.newCustom') }}
            </strong>
            <el-button size="small" text @click="backFromEditor">
              <ArrowLeft :size="14" />&nbsp;{{ t('embedding.backToDetail') }}
            </el-button>
          </div>
          <EmbeddingEditorForm
            :key="editingProfile?.id ?? 'new-embedding'"
            :profile="editingProfile"
            @done="onEmbeddingSaved"
            @cancel="backFromEditor"
            @update:dirty="editorDirty = $event"
          />
        </template>

        <template v-else-if="view === 'edit-rerank'">
          <div class="embedding-manager-main-head">
            <strong>
              {{
                editingRerankProfile
                  ? t('embedding.editRerankProfile')
                  : t('embedding.newCustomRerank')
              }}
            </strong>
            <el-button size="small" text @click="backFromEditor">
              <ArrowLeft :size="14" />&nbsp;{{ t('embedding.backToDetail') }}
            </el-button>
          </div>
          <RerankEditorForm
            :key="editingRerankProfile?.id ?? 'new-rerank'"
            :profile="editingRerankProfile"
            @done="onRerankSaved"
            @cancel="backFromEditor"
            @update:dirty="editorDirty = $event"
          />
        </template>

        <div
          v-else-if="selectionKind === 'rerank' && !rerankEnabled"
          class="embedding-manager-empty settings-desc"
        >
          {{ t('embedding.managerRerankDisabled') }}
        </div>

        <template v-else-if="selectedRow">
          <div class="embedding-manager-detail">
            <div class="embedding-manager-detail-head">
              <div class="embedding-profile-title">
                <div class="embedding-profile-name">
                  <strong>{{ selectedRow.name }}</strong>
                  <span v-if="selectedRow.current" class="embedding-tag current">
                    {{ t('embedding.current') }}
                  </span>
                  <span
                    v-if="selectedRow.statusBadge"
                    class="embedding-tag"
                    :class="{ warn: selectedRow.statusBadge.tone === 'warn' }"
                  >
                    {{ selectedRow.statusBadge.text }}
                  </span>
                </div>
                <div class="settings-desc">{{ selectedRow.meta }}</div>
              </div>
              <div class="embedding-profile-actions">
                <el-button
                  v-if="!selectedRow.current"
                  size="small"
                  type="primary"
                  @click="
                    selectionKind === 'embedding'
                      ? handleEmbeddingSetCurrent(selectedRow.id)
                      : handleRerankSetCurrent(selectedRow.id)
                  "
                >
                  {{ t('embedding.setCurrent') }}
                </el-button>
                <el-button
                  size="small"
                  :loading="selectedRow.testLoading"
                  :disabled="selectedRow.testDisabled"
                  @click="
                    selectionKind === 'embedding'
                      ? handleEmbeddingTest(selectedRow.id)
                      : handleRerankTest(selectedRow.id)
                  "
                >
                  {{ t('embedding.test') }}
                </el-button>
                <el-button
                  size="small"
                  plain
                  @click="selectionKind === 'embedding' ? startEditEmbedding() : startEditRerank()"
                >
                  {{ t('embedding.edit') }}
                </el-button>
                <el-dropdown trigger="click" @command="onDetailCommand">
                  <el-button
                    size="small"
                    :aria-label="t('embedding.moreActions')"
                    :title="t('embedding.moreActions')"
                  >
                    <MoreHorizontal :size="16" />
                  </el-button>
                  <template #dropdown>
                    <el-dropdown-menu>
                      <el-dropdown-item command="delete" class="embedding-dropdown-danger">
                        {{ t('common.delete') }}
                      </el-dropdown-item>
                    </el-dropdown-menu>
                  </template>
                </el-dropdown>
              </div>
            </div>

            <div
              v-if="selectedRow.testResult"
              class="embedding-test embedding-test-banner"
              :class="selectedRow.testResultOk ? 'ok' : 'error'"
              role="status"
            >
              {{ selectedRow.testResult }}
            </div>

            <div class="embedding-detail-card">
              <div class="embedding-detail-card-title">
                {{ t('embedding.connectionSection') }}
              </div>
              <template v-if="selectedRow.showKey">
                <div v-if="keyEditing && keyTarget" class="embedding-key-panel">
                  <div class="embedding-key-panel-title">
                    {{ t('embedding.apiKeyTitle', { name: keyTarget.profileName }) }}
                  </div>
                  <div class="embedding-key-row">
                    <span class="embedding-key-state" :class="{ ok: selectedRow.hasKey }">
                      <KeyRound :size="13" />
                      {{
                        selectedRow.hasKey
                          ? t('embedding.keySavedState')
                          : t('embedding.keyMissingState')
                      }}
                    </span>
                  </div>
                  <el-input
                    v-model="keyValue"
                    type="password"
                    show-password
                    :placeholder="t('embedding.keyPlaceholder')"
                    :aria-label="t('embedding.apiKey')"
                    @keydown.enter="onKeyInputEnter"
                  />
                  <div class="settings-desc">{{ t('embedding.keyHint') }}</div>
                  <div class="embedding-editor-actions">
                    <el-button v-if="selectedRow.hasKey" :disabled="keyBusy" @click="clearKey">
                      {{ t('embedding.clearKey') }}
                    </el-button>
                    <el-button @click="cancelKeyEdit">{{ t('common.cancel') }}</el-button>
                    <el-button
                      type="primary"
                      :disabled="!keyValue.trim()"
                      :loading="keyBusy"
                      @click="saveKey"
                    >
                      {{ t('embedding.saveKey') }}
                    </el-button>
                  </div>
                </div>
                <div v-else class="embedding-key-row">
                  <span class="embedding-key-state" :class="{ ok: selectedRow.hasKey }">
                    <KeyRound :size="13" />
                    {{
                      selectedRow.hasKey
                        ? t('embedding.keySavedState')
                        : t('embedding.keyMissingState')
                    }}
                  </span>
                  <el-button
                    size="small"
                    @click="
                      startKeyEdit(selectionKind, {
                        id: selectedRow.id,
                        name: selectedRow.name,
                        hasKey: selectedRow.hasKey,
                      })
                    "
                  >
                    {{ selectedRow.hasKey ? t('embedding.changeKey') : t('embedding.setKey') }}
                  </el-button>
                </div>
              </template>
              <div
                v-else-if="selectionKind === 'embedding' && selectedEmbeddingProfile && isLocalProfile(selectedEmbeddingProfile)"
                class="embedding-preset-actions"
              >
                <el-button size="small" @click="openLocalPackManager">
                  {{ t('embedding.localPackManage') }}
                </el-button>
              </div>
            </div>

            <div v-if="selectedRow.details.length" class="embedding-detail-card">
              <div class="embedding-detail-card-title">{{ t('embedding.overviewSection') }}</div>
              <div v-for="(line, index) in selectedRow.details" :key="index" class="settings-desc">
                {{ line }}
              </div>
            </div>
          </div>
        </template>

        <div v-else class="embedding-manager-empty settings-desc">
          {{ t('embedding.managerEmpty') }}
        </div>
      </section>
    </div>
  </el-dialog>
</template>