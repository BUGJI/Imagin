<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'

import type {
  EmbeddingProfile,
  EmbeddingProfileConfig,
  EmbeddingTemplate,
  HeaderTemplate,
} from '../../../api/types'
import { t } from '../../../i18n'
import {
  embeddingProfileId,
  isLocalProfile,
  notifySessionOnlyKey,
  saveProfile,
  setActiveProfile,
  setApiKey,
  testProfile,
} from '../../../stores/embedding'
import { toast } from '../../../stores/toast'
import { DEFAULT_MIN_SIMILARITY, recommendedMinSimilarity } from '../../../utils/minSimilarity'
import MinSimilarityControl from './MinSimilarityControl.vue'

const props = defineProps<{
  profile: EmbeddingProfile | null
}>()
const emit = defineEmits<{
  (e: 'done', id: string): void
  (e: 'cancel'): void
  (e: 'update:dirty', value: boolean): void
}>()

interface EditorForm {
  id: string | null
  kind: 'remote' | 'local'
  localConfig: EmbeddingProfileConfig | null
  name: string
  source: string
  presetId: string | null
  template: EmbeddingTemplate | null
  model: string
  deploymentRevision: string
  dim: number
  maxSide: number
  quality: number
  format: string
  queryInstruction: string
  docInstruction: string
  minSimilarity: number | null
  url: string
  headersText: string
  imageBody: string
  textBody: string
  embeddingPath: string
  apiKey: string
}

const editor = reactive<EditorForm>({
  id: null,
  kind: 'remote',
  localConfig: null,
  name: '',
  source: 'custom',
  presetId: null,
  template: null,
  model: '',
  deploymentRevision: '',
  dim: 2048,
  maxSide: 768,
  quality: 85,
  format: 'jpeg',
  queryInstruction: '',
  docInstruction: '',
  minSimilarity: DEFAULT_MIN_SIMILARITY,
  url: '',
  headersText: '',
  imageBody: '',
  textBody: '',
  embeddingPath: '',
  apiKey: '',
})
const saving = ref(false)
const testing = ref(false)
const editorError = ref('')
const templateOpen = ref(false)
const initialSnapshot = ref('')
const editorRecommended = computed(() =>
  recommendedMinSimilarity(
    editor.template?.thresholdCalibration?.recommended ??
      editor.localConfig?.localPack?.thresholdCalibration?.recommended,
  ),
)

const dirty = computed(() => JSON.stringify(editor) !== initialSnapshot.value)
watch(
  dirty,
  (value) => emit('update:dirty', value),
  { immediate: true },
)

function isTemplateError(message: string): boolean {
  return /header|json|unexpected|url|imageBody|textBody|embeddingPath|template/i.test(message)
}

function showEditorError(err: unknown): void {
  const message = String((err as Error)?.message ?? err)
  editorError.value = message
  if (isTemplateError(message)) templateOpen.value = true
}

function copyTemplate(template: EmbeddingTemplate): EmbeddingTemplate {
  return JSON.parse(JSON.stringify(template)) as EmbeddingTemplate
}

function configFromTemplate(
  template: EmbeddingTemplate,
  source: 'preset' | 'custom',
  presetId: string | null,
): EmbeddingProfileConfig {
  const base = copyTemplate(template)
  return {
    kind: 'remote',
    source,
    presetId,
    template: base,
    model: base.model,
    deploymentRevision: base.deploymentRevision,
    dim: base.defaults.dim,
    queryInstruction: base.defaults.queryInstruction,
    docInstruction: base.defaults.docInstruction,
    maxSide: base.defaults.maxSide,
    format: base.defaults.format,
    quality: base.defaults.quality,
    minSimilarity: recommendedMinSimilarity(base.thresholdCalibration?.recommended),
    localPack: null,
  }
}

function defaultTemplate(): EmbeddingTemplate {
  return {
    schemaVersion: 1,
    id: `custom-${Date.now().toString(36)}`,
    name: t('embedding.customDefaultName'),
    modalities: ['text', 'image'],
    model: 'example-vl',
    deploymentRevision: 'custom-v1',
    defaults: {
      dim: 2048,
      queryInstruction: '',
      docInstruction: '',
      maxSide: 768,
      format: 'jpeg',
      quality: 85,
    },
    request: {
      url: 'https://example.com/v1/embeddings',
      headers: [
        { name: 'Authorization', value: 'Bearer {api_key}' },
        { name: 'Content-Type', value: 'application/json' },
      ],
      imageBody:
        '{"model":"{model}","input":{"image":"{image_data_url}"},"dimensions":{dimensions},"encoding_format":"float"}',
      textBody:
        '{"model":"{model}","input":"{text}","dimensions":{dimensions},"encoding_format":"float"}',
    },
    response: { embeddingPath: 'data[0].embedding' },
  }
}

function headersToText(headers: HeaderTemplate[]): string {
  return JSON.stringify(headers, null, 2)
}

function parseHeaders(text: string): HeaderTemplate[] {
  const parsed = JSON.parse(text) as unknown
  if (!Array.isArray(parsed)) throw new Error('headers must be an array')
  return parsed.map((item) => {
    const header = item as Partial<HeaderTemplate>
    if (typeof header.name !== 'string' || typeof header.value !== 'string') {
      throw new Error('invalid header')
    }
    return { name: header.name, value: header.value }
  })
}

function initEditor(profile: EmbeddingProfile | null): void {
  editorError.value = ''
  templateOpen.value = false
  const template = profile ? copyTemplate(profile.config.template) : defaultTemplate()
  const config = profile ? profile.config : configFromTemplate(template, 'custom', null)
  const local = isLocalProfile(profile)
  editor.id = profile?.id ?? null
  editor.kind = local ? 'local' : 'remote'
  editor.localConfig =
    local && profile ? (JSON.parse(JSON.stringify(profile.config)) as EmbeddingProfileConfig) : null
  editor.name = profile?.name ?? t('embedding.customDefaultName')
  editor.source = config.source
  editor.presetId = config.presetId ?? null
  editor.template = template
  editor.model = config.model
  editor.deploymentRevision = config.deploymentRevision
  editor.dim = config.dim
  editor.maxSide = config.maxSide
  editor.quality = config.quality
  editor.format = config.format
  editor.queryInstruction = config.queryInstruction
  editor.docInstruction = config.docInstruction
  editor.minSimilarity = config.minSimilarity ?? null
  editor.url = template.request.url
  editor.headersText = headersToText(template.request.headers)
  editor.imageBody = template.request.imageBody
  editor.textBody = template.request.textBody
  editor.embeddingPath = template.response.embeddingPath
  editor.apiKey = ''
  initialSnapshot.value = JSON.stringify(editor)
}

function buildConfigFromEditor(): EmbeddingProfileConfig {
  if (!editor.name.trim()) throw new Error('nameRequired')
  if (editor.kind === 'local') {
    if (!editor.localConfig?.localPack) throw new Error('localPackRequired')
    return {
      ...editor.localConfig,
      kind: 'local',
      source: 'local',
      queryInstruction: editor.queryInstruction,
      docInstruction: editor.docInstruction,
      minSimilarity: editor.minSimilarity,
    }
  }
  const base = editor.template ? copyTemplate(editor.template) : defaultTemplate()
  const id = base.id || `custom-${Date.now().toString(36)}`
  if (!editor.model.trim()) throw new Error('modelRequired')
  if (!editor.deploymentRevision.trim()) throw new Error('deploymentRevisionRequired')
  const headers = parseHeaders(editor.headersText)
  const template: EmbeddingTemplate = {
    ...base,
    id,
    name: editor.name.trim(),
    model: editor.model.trim(),
    deploymentRevision: editor.deploymentRevision.trim(),
    defaults: {
      dim: editor.dim,
      queryInstruction: editor.queryInstruction,
      docInstruction: editor.docInstruction,
      maxSide: editor.maxSide,
      format: editor.format,
      quality: editor.quality,
    },
    request: {
      url: editor.url.trim(),
      headers,
      imageBody: editor.imageBody,
      textBody: editor.textBody,
    },
    response: { embeddingPath: editor.embeddingPath },
  }
  return {
    kind: 'remote',
    source: editor.source || 'custom',
    presetId: editor.presetId,
    template,
    model: editor.model.trim(),
    deploymentRevision: editor.deploymentRevision.trim(),
    dim: editor.dim,
    queryInstruction: editor.queryInstruction,
    docInstruction: editor.docInstruction,
    maxSide: editor.maxSide,
    format: editor.format,
    quality: editor.quality,
    minSimilarity: editor.minSimilarity,
    localPack: null,
  }
}

async function testEditor(): Promise<void> {
  editorError.value = ''
  let config: EmbeddingProfileConfig
  try {
    config = buildConfigFromEditor()
  } catch (err) {
    showEditorError(err)
    return
  }
  testing.value = true
  try {
    const result = await testProfile(
      { id: editor.id, name: editor.name.trim() || 'test', config },
      editor.apiKey || undefined,
    )
    toast.success(
      t('embedding.testOk', { dim: result.dim, image: result.imageMs, text: result.textMs }),
    )
  } catch (err) {
    toast.error(err)
  } finally {
    testing.value = false
  }
}

async function saveEditor(): Promise<void> {
  editorError.value = ''
  let config: EmbeddingProfileConfig
  try {
    config = buildConfigFromEditor()
  } catch (err) {
    showEditorError(err)
    return
  }
  saving.value = true
  try {
    const saved = await saveProfile({
      id: editor.id,
      name: editor.name.trim(),
      config,
    })
    if (editor.apiKey && editor.kind === 'remote') {
      const persisted = await setApiKey(saved.profile.id, editor.apiKey)
      if (!persisted) notifySessionOnlyKey()
    }
    if (!embeddingProfileId.value) await setActiveProfile(saved.profile.id)
    if (saved.needsRebuild) {
      toast.info(t('embedding.savedNeedsRebuild'))
    } else {
      toast.success(t('embedding.profileSaved', { name: saved.profile.name }))
    }
    emit('done', saved.profile.id)
  } catch (err) {
    toast.error(err)
  } finally {
    saving.value = false
  }
}

initEditor(props.profile)
</script>

<template>
  <div class="embedding-editor">
    <div v-if="editorError" class="embedding-error embedding-editor-error" role="alert">
      {{ t(`errors.invalidEmbeddingTemplate`) }}: {{ editorError }}
    </div>
    <el-form label-position="top" @submit.prevent>
      <section class="embedding-editor-card">
        <div class="embedding-editor-section">{{ t('embedding.editorBasic') }}</div>
        <el-form-item :label="t('embedding.name')">
          <el-input v-model="editor.name" :aria-label="t('embedding.name')" />
        </el-form-item>
        <div v-if="editor.kind === 'local'" class="settings-desc">
          {{ t('embedding.localEditorHint', { name: editor.localConfig?.localPack?.displayName ?? '' }) }}
        </div>
        <div v-if="editor.kind === 'remote'" class="embedding-form-grid">
          <el-form-item :label="t('embedding.model')">
            <el-input v-model="editor.model" />
          </el-form-item>
          <el-form-item :label="t('embedding.deploymentRevision')">
            <el-input v-model="editor.deploymentRevision" />
          </el-form-item>
          <el-form-item :label="t('embedding.dimension')">
            <el-input-number v-model="editor.dim" :min="1" :max="8192" :precision="0" />
          </el-form-item>
        </div>
      </section>

      <section class="embedding-editor-card">
        <div class="embedding-editor-section">{{ t('embedding.editorPreprocess') }}</div>
        <div class="embedding-form-grid">
          <template v-if="editor.kind === 'remote'">
            <el-form-item :label="t('embedding.maxSide')">
              <el-input-number v-model="editor.maxSide" :min="224" :max="2048" :precision="0" />
            </el-form-item>
            <el-form-item :label="t('embedding.quality')">
              <el-input-number v-model="editor.quality" :min="60" :max="95" :precision="0" />
            </el-form-item>
            <el-form-item :label="t('embedding.format')">
              <el-select v-model="editor.format">
                <el-option label="JPEG" value="jpeg" />
                <el-option label="PNG" value="png" />
                <el-option label="WebP" value="webp" />
              </el-select>
            </el-form-item>
          </template>
          <el-form-item :label="t('embedding.queryInstruction')" class="embedding-form-full">
            <el-input v-model="editor.queryInstruction" />
          </el-form-item>
          <el-form-item
            v-if="editor.kind === 'remote'"
            :label="t('embedding.docInstruction')"
            class="embedding-form-full"
          >
            <el-input v-model="editor.docInstruction" />
          </el-form-item>
        </div>
      </section>

      <section class="embedding-editor-card">
        <div class="embedding-editor-section">{{ t('embedding.minSimilarity') }}</div>
        <MinSimilarityControl v-model="editor.minSimilarity" :recommended="editorRecommended" />
        <div
          v-if="typeof editor.minSimilarity === 'number' && Math.abs(editor.minSimilarity - editorRecommended) >= 1e-6"
          class="settings-desc"
        >
          {{ t('embedding.thresholdRecalibrateHint', { recommended: editorRecommended.toFixed(2) }) }}
        </div>
      </section>

      <template v-if="editor.kind === 'remote'">
        <section class="embedding-editor-card">
          <div class="embedding-editor-section">{{ t('embedding.connectionSection') }}</div>
          <el-form-item :label="t('embedding.apiKey')">
            <el-input
              v-model="editor.apiKey"
              type="password"
              show-password
              :placeholder="editor.id ? t('embedding.keyKeepPlaceholder') : t('embedding.keyPlaceholder')"
            />
          </el-form-item>
          <div class="settings-desc">{{ t('embedding.keyHint') }}</div>
        </section>

        <section class="embedding-editor-card">
          <details class="embedding-details embedding-editor-template" :open="templateOpen">
            <summary class="embedding-details-summary">
              <span>{{ t('embedding.editorTemplate') }}</span>
            </summary>
            <div class="embedding-details-body">
              <el-form-item :label="t('embedding.url')">
                <el-input v-model="editor.url" />
              </el-form-item>
              <el-form-item :label="t('embedding.headers')">
                <el-input v-model="editor.headersText" type="textarea" :rows="4" />
              </el-form-item>
              <el-form-item :label="t('embedding.imageBody')">
                <el-input v-model="editor.imageBody" type="textarea" :rows="3" />
              </el-form-item>
              <el-form-item :label="t('embedding.textBody')">
                <el-input v-model="editor.textBody" type="textarea" :rows="3" />
              </el-form-item>
              <el-form-item :label="t('embedding.embeddingPath')">
                <el-input v-model="editor.embeddingPath" />
              </el-form-item>
            </div>
          </details>
        </section>
      </template>
    </el-form>
    <div class="embedding-editor-actions">
      <el-button @click="emit('cancel')">{{ t('common.cancel') }}</el-button>
      <el-button :loading="testing" @click="testEditor">{{ t('embedding.test') }}</el-button>
      <el-button type="primary" :loading="saving" @click="saveEditor">
        {{ t('embedding.validateAndSave') }}
      </el-button>
    </div>
  </div>
</template>