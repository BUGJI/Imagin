import assert from 'node:assert/strict'
import test from 'node:test'
import { mockIPC } from '@tauri-apps/api/mocks'
import './registerSource.mjs'

globalThis.window = { crypto, setTimeout, clearTimeout }
Object.defineProperty(globalThis, 'localStorage', {
  configurable: true,
  value: { getItem: () => null, setItem() {} },
})
const {
  initJob,
  disposeJob,
  enqueue,
  isJobPaused,
  job,
  pauseJob,
  resumeJob,
  isBackgroundMode,
  isBlockingMode,
  blockingJob,
  overlayJob,
  minimizedJob,
  canMinimizeMode,
  minimizeJob,
  restoreJob,
} = await import('../src/stores/job.ts')
const running = { rootId: 1, mode: 'update', phase: 'scan' }
const tick = () => new Promise(setImmediate)

// 在 IPC 层控制每个监听的成功、失败和返回时机，保留真实的 Tauri 事件包装。
function setup(t, { listen, status, start, listRoots, pause, resume } = {}) {
  const listeners = new Map()
  mockIPC(async (cmd, args) => {
    if (cmd === 'plugin:event|listen') {
      await listen?.(args.event)
      listeners.set(args.handler, args.event)
      return args.handler
    }
    if (cmd === 'plugin:event|unlisten') {
      listeners.delete(args.eventId)
      return
    }
    if (cmd === 'get_job_status') return status?.() ?? null
    if (cmd === 'start_cache_job' && start) return start(args)
    if (cmd === 'list_roots' && listRoots) return listRoots()
    if (cmd === 'pause_cache_job') return pause?.() ?? true
    if (cmd === 'resume_cache_job') return resume?.() ?? true
    assert.fail('未模拟的命令 ' + cmd)
  })
  t.after(() => {
    disposeJob()
    job.running = job.progress = job.lastDone = null
    job.minimized = false
  })
  return {
    events: () => [...listeners.values()].sort(),
    emit(event, payload) {
      for (const [id, name] of listeners) {
        if (name === event) window.__TAURI_INTERNALS__.runCallback(id, { event, id, payload })
      }
    },
  }
}

test('部分订阅失败后释放成功的监听，重试可正常接收进度和完成事件', async (t) => {
  let fail = true
  const { events, emit } = setup(t, {
    listen(event) {
      if (fail && event === 'job-done') throw new Error('订阅失败')
    },
  })
  const attempts = await Promise.allSettled([initJob(), initJob()])
  assert.deepEqual(attempts.map((a) => a.reason?.message), ['订阅失败', '订阅失败'])
  assert.equal(job.initialized, false)
  assert.deepEqual(events(), [])

  fail = false
  await initJob()
  await initJob()
  assert.equal(job.initialized, true)
  assert.deepEqual(events(), ['job-done', 'job-progress', 'library-changed'])
  emit('job-progress', { ...running, processed: 23 })
  assert.equal(job.progress.processed, 23)
  emit('job-done', { ...running, cancelled: true })
  await tick()
  assert.equal(job.running, null)
  assert.equal(job.lastDone.rootId, 1)
  disposeJob()
  assert.deepEqual(events(), [])
})

test('暂停、继续与部分失败结果在界面状态中保持一致', async (t) => {
  const calls = []
  const { emit } = setup(t, {
    status: () => ({ ...running, paused: false }),
    pause() {
      calls.push('pause')
      return true
    },
    resume() {
      calls.push('resume')
      return true
    },
  })
  await initJob()
  assert.equal(job.running.mode, 'update')
  assert.equal(isJobPaused(), false)

  await pauseJob()
  assert.deepEqual(calls, ['pause'])
  assert.equal(job.running.paused, true)
  assert.equal(job.progress.paused, true)
  assert.equal(isJobPaused(), true)

  emit('job-progress', { ...running, processed: 5, paused: true })
  assert.equal(job.progress.processed, 5)
  assert.equal(job.running.paused, true)

  await resumeJob()
  assert.deepEqual(calls, ['pause', 'resume'])
  assert.equal(job.running.paused, false)
  assert.equal(job.progress.paused, false)

  emit('job-done', {
    ...running,
    cancelled: false,
    outcome: 'partialFailure',
    total: 10,
    processed: 10,
    succeeded: 7,
    failed: 1,
    skipped: 2,
    scanComplete: true,
    scanErrorSamples: [],
    elapsedMs: 10,
  })
  await tick()
  assert.equal(job.lastDone.outcome, 'partialFailure')
  assert.equal(job.lastDone.skipped, 2)
  assert.equal(job.running, null)
})

test('订阅中卸载，迟到的监听会自行释放且不影响重新挂载', async (t) => {
  const late = Promise.withResolvers()
  let delay = true
  let reads = 0
  const { events } = setup(t, {
    listen: (event) => delay && event === 'job-progress' ? late.promise : undefined,
    status() { reads++ },
  })
  const old = initJob()
  await tick()
  disposeJob()
  assert.deepEqual(events(), [])
  delay = false
  await initJob()
  late.resolve()
  await old
  assert.deepEqual(events(), ['job-done', 'job-progress', 'library-changed'])
  assert.equal(reads, 1)
})

test('卸载前发出的状态查询不能覆盖重新挂载后的任务', async (t) => {
  const late = Promise.withResolvers()
  const current = { ...running, rootId: 2 }
  let reads = 0
  setup(t, { status: () => ++reads === 1 ? late.promise : current })
  const old = initJob()
  await tick()
  disposeJob()
  await initJob()
  late.resolve(running)
  await old
  assert.deepEqual(job.running, current)
})

test('查询状态期间新任务启动并结束，迟到的状态不能重新打开遮罩', async (t) => {
  const late = Promise.withResolvers()
  const starts = []
  const { emit } = setup(t, { status: () => late.promise, start: (args) => starts.push(args) })
  const ready = initJob()
  await tick()
  enqueue(1)
  await tick()
  assert.deepEqual(starts, [{ rootId: 1, mode: 'update' }])
  assert.deepEqual(job.running, running)
  emit('job-done', { ...running, cancelled: true })
  await tick()
  late.resolve(running)
  await ready
  assert.equal(job.lastDone.rootId, 1)
  assert.equal(job.running, null)
  assert.equal(job.progress, null)
})

test('查询期间收到进度时保留新进度，离线期间结束的任务在重连时清除', async (t) => {
  const late = Promise.withResolvers()
  const { emit } = setup(t, { status: () => late.promise })
  const ready = initJob()
  await tick()
  emit('job-progress', { ...running, processed: 23 })
  late.resolve(null)
  await ready
  assert.equal(job.progress.processed, 23)
  disposeJob()
  await initJob()
  assert.equal(job.running, null)
  assert.equal(job.progress, null)
})

test('OCR 与向量任务不视为阻塞型，弹窗最小化后切换为后台任务卡', () => {
  const previous = job.running
  const previousMinimized = job.minimized
  try {
    for (const mode of ['ocr', 'ocr-rebuild', 'ocr-clear', 'embed', 'embed-retry', 'embed-rebuild', 'embed-clear']) {
      assert.equal(isBackgroundMode(mode), true)
      assert.equal(isBlockingMode(mode), false)
    }
    for (const mode of ['update', 'rebuild', 'scan-cache', 'clean']) {
      assert.equal(isBackgroundMode(mode), false)
      assert.equal(isBlockingMode(mode), true)
    }

    job.running = { rootId: 1, mode: 'ocr', phase: 'ocr' }
    job.minimized = false
    assert.equal(blockingJob.value, null)
    assert.equal(overlayJob.value?.mode, 'ocr')

    minimizeJob()
    assert.equal(job.minimized, true)
    assert.equal(overlayJob.value, null)

    restoreJob()
    assert.equal(job.minimized, false)
    assert.equal(overlayJob.value?.mode, 'ocr')

    job.running = { rootId: 1, mode: 'rebuild', phase: 'scan' }
    assert.equal(blockingJob.value?.mode, 'rebuild')
    assert.equal(overlayJob.value?.mode, 'rebuild')
    assert.equal(canMinimizeMode('update'), false)
    assert.equal(canMinimizeMode('rebuild'), false)
    assert.equal(canMinimizeMode('scan-cache'), true)
    minimizeJob()
    assert.equal(job.minimized, false)
    assert.equal(overlayJob.value?.mode, 'rebuild')
    assert.equal(minimizedJob.value, null)

    // 即使状态里残留最小化标记，缩略图任务也必须保持弹窗
    job.minimized = true
    assert.equal(overlayJob.value?.mode, 'rebuild')
    assert.equal(minimizedJob.value, null)
  } finally {
    job.running = previous
    job.minimized = previousMinimized
  }
})

test('旧任务的图库刷新迟到时不能清掉重新挂载后的同目录任务', async (t) => {
  const roots = Promise.withResolvers()
  const { emit } = setup(t, { status: () => running, listRoots: () => roots.promise })
  await initJob()
  emit('library-changed', { rootId: 1 })
  emit('job-done', { ...running, cancelled: true })
  await tick()
  assert.equal(job.running.phase, 'refresh')
  disposeJob()
  await initJob()
  roots.resolve([])
  await tick()
  assert.deepEqual(job.running, running)
})
