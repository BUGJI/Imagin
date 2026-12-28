import assert from 'node:assert/strict'
import test from 'node:test'
import { queueJob } from '../src/utils/jobQueue.ts'
import { SETTINGS } from '../src/types/settings.ts'

test('OCR and automatic processing are both opt-in', () => {
  assert.equal(SETTINGS.ocrEnabled.default, false)
  assert.equal(SETTINGS.ocrAutoAfterUpdate.default, false)
})

test('maintenance and OCR on one root retain order and never downgrade queued rebuilds', () => {
  const queue = []
  for (const mode of ['update', 'clean', 'ocr', 'ocr-rebuild', 'ocr', 'ocr-clear', 'ocr']) {
    queueJob(queue, null, 2, mode)
  }
  assert.deepEqual(queue.map(job => job.mode), ['update', 'clean', 'ocr-rebuild', 'ocr-clear', 'ocr'])
})

test('suppress duplicate active work while allowing unrelated tasks and explicit rebuilds', () => {
  const queue = []
  const active = { rootId: 1, mode: 'update', phase: 'scan' }
  assert.equal(queueJob(queue, active, 1, 'update'), false)
  assert.equal(queueJob(queue, active, 1, 'rebuild'), true)
  assert.equal(queueJob(queue, active, 1, 'update'), false)
  assert.equal(queueJob(queue, active, 1, 'ocr'), true)
  assert.equal(queueJob(queue, active, 2, 'ocr'), true)
  assert.deepEqual(queue.map(job => [job.rootId, job.mode]), [[1, 'rebuild'], [1, 'ocr'], [2, 'ocr']])
})
