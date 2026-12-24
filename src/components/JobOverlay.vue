<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { LoaderCircle, Square } from 'lucide-vue-next'

import { MODE_LABELS, cancelJob, job } from '../stores/job'
import { library } from '../stores/library'
import { rootDisplayName } from '../stores/rootPrefs'

const dialogRef = ref<HTMLDivElement | null>(null)
let previouslyFocused: HTMLElement | null = null
let wasVisible = false

const visible = computed(() => job.running !== null)
const phase = computed(() => job.progress?.phase ?? job.running?.phase ?? 'scan')

const percent = computed(() => {
  const progress = job.progress
  if (!progress || progress.phase === 'scan' || progress.total <= 0) return 0
  return Math.min(100, Math.max(0, Math.round((progress.processed / progress.total) * 100)))
})

const modeLabel = computed(() => {
  const mode = job.running?.mode
  if (!mode) return ''
  return MODE_LABELS[mode as keyof typeof MODE_LABELS] ?? '缓存任务'
})

const rootName = computed(() => {
  const rootId = job.running?.rootId
  if (rootId === undefined) return ''
  const root = library.roots.find((item) => item.id === rootId)
  return root ? rootDisplayName(root) : ''
})

const indeterminate = computed(() => phase.value === 'scan' || phase.value === 'refresh')

const statusText = computed(() => {
  if (!job.running) return ''
  const p = job.progress
  if (phase.value === 'refresh') {
    return '正在刷新图库列表…'
  }
  if (phase.value === 'scan') {
    const errors = p?.scanErrors ? ` · ${p.scanErrors} 个路径无法访问` : ''
    return `正在扫描目录 · 已发现 ${p?.processed ?? 0} 张图片${errors}`
  }
  if (phase.value === 'scan-cache' || phase.value === 'clean') {
    const label = phase.value === 'scan-cache' ? '正在扫描已有缓存' : '正在清理失效缓存'
    const errors = p?.scanErrors ? ` · ${p.scanErrors} 个路径异常` : ''
    return `${label} · ${p?.processed ?? 0} / ${p?.total ?? 0}${errors}`
  }
  return `正在生成缩略图 · ${p?.processed ?? 0} / ${p?.total ?? 0} · ${percent.value}%`
})

const detailText = computed(() => {
  const p = job.progress
  if (phase.value !== 'thumb' || !p) return ''
  const parts: string[] = []
  if (p.succeeded > 0) parts.push(`成功 ${p.succeeded}`)
  if (p.failed > 0) parts.push(`失败 ${p.failed}`)
  if (p.thumbSkipped > 0) parts.push(`跳过压缩 ${p.thumbSkipped}`)
  return parts.join(' · ')
})

watch(
  visible,
  async (open) => {
    if (open) {
      previouslyFocused = document.activeElement instanceof HTMLElement ? document.activeElement : null
      await nextTick()
      dialogRef.value?.focus({ preventScroll: true })
    } else if (wasVisible) {
      const previous = previouslyFocused
      previouslyFocused = null
      if (previous && previous.isConnected) previous.focus({ preventScroll: true })
    }
    wasVisible = open
  },
  { immediate: true },
)

function onDialogKeydown(event: KeyboardEvent): void {
  if (event.key !== 'Tab') return
  event.preventDefault()
  const buttons = Array.from(
    dialogRef.value?.querySelectorAll<HTMLElement>('button:not([disabled])') ?? [],
  )
  if (buttons.length === 0) {
    dialogRef.value?.focus({ preventScroll: true })
    return
  }
  const current = document.activeElement
  const index = buttons.indexOf(current as HTMLElement)
  if (index < 0) {
    buttons[event.shiftKey ? buttons.length - 1 : 0]?.focus({ preventScroll: true })
    return
  }
  const next = (index + (event.shiftKey ? -1 : 1) + buttons.length) % buttons.length
  buttons[next]?.focus({ preventScroll: true })
}
</script>

<template>
  <Transition name="fade">
    <div
      v-if="visible"
      class="job-overlay"
      @wheel.prevent
      @touchmove.prevent
      @contextmenu.prevent
    >
      <div
        ref="dialogRef"
        class="job-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="job-overlay-title"
        aria-describedby="job-overlay-desc"
        tabindex="-1"
        @keydown="onDialogKeydown"
      >
        <div class="job-dialog-head">
          <span class="job-dialog-icon" aria-hidden="true">
            <LoaderCircle :size="18" class="spinning" />
          </span>
          <div class="job-dialog-titles">
            <h2 id="job-overlay-title">{{ modeLabel }}</h2>
            <p id="job-overlay-desc">
              {{ rootName ? `文件夹「${rootName}」` : '图库缓存' }}
            </p>
          </div>
        </div>

        <div class="job-dialog-body">
          <div class="job-dialog-status" role="status" aria-live="polite">{{ statusText }}</div>
          <div
            class="job-progress"
            :class="{ indeterminate }"
            role="progressbar"
            aria-valuemin="0"
            aria-valuemax="100"
            :aria-valuenow="indeterminate ? undefined : percent"
          >
            <i :style="{ width: indeterminate ? undefined : `${percent}%` }"></i>
          </div>
          <div v-if="detailText || job.queue.length > 0" class="job-dialog-meta">
            <span v-if="detailText">{{ detailText }}</span>
            <span v-if="job.queue.length > 0">队列中还有 {{ job.queue.length }} 个任务</span>
          </div>
        </div>

        <div class="job-dialog-actions">
          <el-button type="danger" plain :loading="job.cancelling" @click="cancelJob">
            <Square v-if="!job.cancelling" :size="13" />
            <span>{{ job.cancelling ? '正在取消…' : '取消任务' }}</span>
          </el-button>
        </div>
      </div>
    </div>
  </Transition>
</template>
