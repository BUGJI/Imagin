<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'

import type {
  HeaderTemplate,
  RerankProfile,
  RerankProfileConfig,
  RerankTemplate,
} from '../../../api/types'
import { t } from '../../../i18n'
import {
  notifySessionOnlyKey,
  rerankConfigFromTemplate,
  rerankProfileId,
  saveRerankProfile,
  setRerankApiKey,
  testRerankProfile,
} from '../../../stores/embedding'
import { toast } from '../../../stores/toast'

const props = defineProps<{
  profile: RerankProfile | null
}>()
const emit = defineEmits<{
  (e: 'done', id: string): void
  (e: 'cancel'): void
  (e: 'update:dirty', value: boolean): void
}>()

interface RerankEditorForm {
  id: string | null
  name: string
  model: string
  deploymentRevision: string
  instruction: string
  maxSide: number
  quality: number
  format: string
  url: string
  headersText: string
  body: string
  documentTemplate: string
  listPath: string
  scorePath: string
  indexPath: string
  order: string
  scoreTransform: string
  apiKey: string
}

const editor = reactive<RerankEditorForm>({
  id: null,
  name: '',
  model: '',
  deploymentRevision: '',
  instruction: '',
  maxSide: 512,
  quality: 80,
  format: 'jpeg',
  url: '',
  headersText: '',
  body: '',
  documentTemplate: '',
  listPath: '',
  scorePath: '',
  indexPath: '',
  order: 'index',
  scoreTransform: 'none',
  apiKey: '',
})
const saving = ref(false)
const testing = ref(false)
const editorError = ref('')
const templateOpen = ref(false)
const initialSnapshot = ref('')

const dirty = computed(() => JSON.stringify(editor) !== initialSnapshot.value)
watch(
  dirty,
  (value) => emit('update:dirty', value),
  { immediate: true },
)

function isTemplateError(message: string): boolean {
  return /header|json|unexpected|url|body|documentTemplate|listPath|scorePath|indexPath|template/i.test(
    message,
  )
}

function showEditorError(err: unknown): void {
  const message = String((err as Error)?.message ?? err)
  editorError.value = message
  if (isTemplateError(message)) templateOpen.value = true
}

function copyTemplate(template: RerankTemplate): RerankTemplate {
  return JSON.parse(JSON.stringify(template)) as RerankTemplate
}

function defaultRerankTemplate(): RerankTemplate {
  return {
    schemaVersion: 1,
    id: `custom-rerank-${Date.now().toString(36)}`,
    name: t('embedding.rerankCustomDefaultName'),
    model: 'example-vl-reranker',
    deploymentRevision: 'custom-v1',
    defaults: {
      instruction: "Retrieve images relevant to the user's query.",
      maxSide: 512,
      format: 'jpeg',
      quality: 80,
    },
    request: {
      url: 'https://example.com/v1/rerank',
      headers: [
        { name: 'Authorization', value: 'Bearer {api_key}' },
        { name: 'Content-Type', value: 'application/json' },
      ],
      body:
        '{"model":"{model}","query":"{query}","documents":[{documents}],"instruction":"{instruction}"}',
      documentTemplate: '{"image":"{image_data_url}"}',
    },
    response: {
      listPath: 'results',
      scorePath: 'relevance_score',
      indexPath: 'index',
      order: 'index',
      scoreTransform: 'none',
    },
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

function initEditor(profile: RerankProfile | null): void {
  editorError.value = ''
  templateOpen.value = false
  const template = profile ? copyTemplate(profile.config.template) : defaultRerankTemplate()
  const config = profile ? profile.config : rerankConfigFromTemplate(template)
  editor.id = profile?.id ?? null
  editor.name = profile?.name ?? t('embedding.rerankCustomDefaultName')
  editor.model = config.model
  editor.deploymentRevision = config.deploymentRevision
  editor.instruction = config.instruction
  editor.maxSide = config.maxSide
  editor.quality = config.quality
  editor.format = config.format
  editor.url = template.request.url
  editor.headersText = headersToText(template.request.headers)
  editor.body = template.request.body
  editor.documentTemplate = template.request.documentTemplate
  editor.listPath = template.response.listPath
  editor.scorePath = template.response.scorePath
  editor.indexPath = template.response.indexPath
  editor.order = template.response.order
  editor.scoreTransform = template.response.scoreTransform
  editor.apiKey = ''
  initialSnapshot.value = JSON.stringify(editor)
}

function buildRerankConfigFromEditor(): RerankProfileConfig {
  if (!editor.name.trim()) throw new Error('nameRequired')
  if (!editor.model.trim()) throw new Error('modelRequired')
  if (!editor.deploymentRevision.trim()) throw new Error('deploymentRevisionRequired')
  const headers = parseHeaders(editor.headersText)
  const baseTemplate = props.profile ? copyTemplate(props.profile.config.template) : defaultRerankTemplate()
  const template: RerankTemplate = {
    ...baseTemplate,
    id: baseTemplate.id || `custom-rerank-${Date.now().toString(36)}`,
    name: editor.name.trim(),
    model: editor.model.trim(),
    deploymentRevision: editor.deploymentRevision.trim(),
    defaults: {
      instruction: editor.instruction,
      maxSide: editor.maxSide,
      format: editor.format,
      quality: editor.quality,
    },
    request: {
      url: editor.url.trim(),
      headers,
      body: editor.body,
      documentTemplate: editor.documentTemplate,
    },
    response: {
      listPath: editor.listPath,
      scorePath: editor.scorePath,
      indexPath: editor.indexPath,
      order: editor.order,
      scoreTransform: editor.scoreTransform,
    },
  }
  return {
    template,
    model: editor.model.trim(),
    deploymentRevision: editor.deploymentRevision.trim(),
    instruction: editor.instruction,
    maxSide: editor.maxSide,
    format: editor.format,
    quality: editor.quality,
  }
}

async function testEditor(): Promise<void> {
  editorError.value = ''
  let config: RerankProfileConfig
  try {
    config = buildRerankConfigFromEditor()
  } catch (err) {
    showEditorError(err)
    return
  }
  testing.value = true
  try {
    const result = await testRerankProfile(
      { id: editor.id, name: editor.name.trim() || 'test', config },
      editor.apiKey || undefined,
    )
    toast.success(t('embedding.rerankTestOk', { count: result.count, ms: result.ms }))
  } catch (err) {
    toast.error(err)
  } finally {
    testing.value = false
  }
}

async function saveEditor(): Promise<void> {
  editorError.value = ''
  let config: RerankProfileConfig
  try {
    config = buildRerankConfigFromEditor()
  } catch (err) {
    showEditorError(err)
    return
  }
  saving.value = true
  try {
    const saved = await saveRerankProfile({
      id: editor.id,
      name: editor.name.trim(),
      config,
    })
    if (editor.apiKey) {
      const persisted = await setRerankApiKey(saved.profile.id, editor.apiKey)
      if (!persisted) notifySessionOnlyKey()
    }
    if (!rerankProfileId.value) rerankProfileId.value = saved.profile.id
    toast.success(t('embedding.rerankProfileSaved', { name: saved.profile.name }))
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
        <div class="embedding-form-grid">
          <el-form-item :label="t('embedding.model')">
            <el-input v-model="editor.model" />
          </el-form-item>
          <el-form-item :label="t('embedding.deploymentRevision')">
            <el-input v-model="editor.deploymentRevision" />
          </el-form-item>
        </div>
      </section>

      <section class="embedding-editor-card">
        <div class="embedding-editor-section">{{ t('embedding.editorPreprocess') }}</div>
        <div class="embedding-form-grid">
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
        </div>
        <el-form-item :label="t('embedding.rerankInstruction')">
          <el-input v-model="editor.instruction" />
        </el-form-item>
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
            <el-form-item :label="t('embedding.rerankBody')">
              <el-input v-model="editor.body" type="textarea" :rows="3" />
            </el-form-item>
            <el-form-item :label="t('embedding.rerankDocumentTemplate')">
              <el-input v-model="editor.documentTemplate" type="textarea" :rows="2" />
            </el-form-item>
            <div class="embedding-form-grid">
              <el-form-item :label="t('embedding.rerankListPath')">
                <el-input v-model="editor.listPath" />
              </el-form-item>
              <el-form-item :label="t('embedding.rerankScorePath')">
                <el-input v-model="editor.scorePath" />
              </el-form-item>
              <el-form-item :label="t('embedding.rerankIndexPath')">
                <el-input v-model="editor.indexPath" />
              </el-form-item>
              <el-form-item :label="t('embedding.rerankOrder')">
                <el-select v-model="editor.order">
                  <el-option :label="t('embedding.rerankOrderIndex')" value="index" />
                  <el-option :label="t('embedding.rerankOrderInput')" value="input" />
                </el-select>
              </el-form-item>
              <el-form-item :label="t('embedding.rerankScoreTransform')">
                <el-select v-model="editor.scoreTransform">
                  <el-option :label="t('embedding.rerankTransformNone')" value="none" />
                  <el-option :label="t('embedding.rerankTransformSigmoid')" value="sigmoid" />
                </el-select>
              </el-form-item>
            </div>
          </div>
        </details>
      </section>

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