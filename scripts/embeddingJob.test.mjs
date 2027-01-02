import assert from 'node:assert/strict'
import test from 'node:test'
import './registerSource.mjs'

const { queueJob } = await import('../src/utils/jobQueue.ts')

const target = (over = {}) => ({
  profileId: 'p1',
  revision: 1,
  imageKey: 'space-a',
  trigger: 'manual',
  ...over,
})

test('embedding jobs dedupe identical target and operation, clear and rebuild are barriers', () => {
  const queue = []
  assert.equal(queueJob(queue, null, 1, 'embed', target()), true)
  assert.equal(queueJob(queue, null, 1, 'embed', target()), false)
  // Different profile revision or space or operation queues separately.
  assert.equal(queueJob(queue, null, 1, 'embed', target({ revision: 2 })), true)
  assert.equal(queueJob(queue, null, 1, 'embed-retry', target()), true)
  assert.equal(queueJob(queue, null, 1, 'embed-rebuild', target()), true)
  assert.equal(queueJob(queue, null, 1, 'embed-rebuild', target()), false)
  assert.deepEqual(
    queue.map((job) => job.mode),
    ['embed', 'embed', 'embed-retry', 'embed-rebuild'],
  )
  // Clear is a barrier and never merges across other embed operations.
  assert.equal(queueJob(queue, null, 1, 'embed-clear', { imageKey: 'space-a' }), true)
  assert.equal(queueJob(queue, null, 1, 'embed-clear', { imageKey: 'space-a' }), false)
  assert.equal(queueJob(queue, null, 1, 'embed-clear', { imageKey: 'space-b' }), true)
  // Same target after a clear barrier is new work, not a duplicate before the barrier.
  assert.equal(queueJob(queue, null, 1, 'embed', target()), true)
  assert.deepEqual(
    queue.slice(-4).map((job) => job.mode),
    ['embed-rebuild', 'embed-clear', 'embed-clear', 'embed'],
  )
  assert.equal(queue.at(-1).mode, 'embed')
  assert.equal(queue.at(-1).target?.revision, 1)
  // Duplicate of the post-barrier job is still suppressed.
  assert.equal(queueJob(queue, null, 1, 'embed', target()), false)
})

test('automatic embedding jobs keep separate update manifests', () => {
  const queue = []
  const auto = (updateId) => target({ trigger: 'auto', updateId })
  assert.equal(queueJob(queue, null, 1, 'embed', auto('u1')), true)
  assert.equal(queueJob(queue, null, 1, 'embed', auto('u1')), false)
  assert.equal(queueJob(queue, null, 1, 'embed', auto('u2')), true)
  assert.equal(queueJob(queue, null, 1, 'embed', target({ trigger: 'auto', updateId: null })), true)
  assert.deepEqual(queue.map((job) => job.target?.updateId), ['u1', 'u2', null])
})

test('single-image retries keep their own target key', () => {
  const queue = []
  assert.equal(queueJob(queue, null, 1, 'embed-retry', target({ rel: 'pics/a.jpg' })), true)
  assert.equal(queueJob(queue, null, 1, 'embed-retry', target({ rel: 'pics/a.jpg' })), false)
  assert.equal(queueJob(queue, null, 1, 'embed-retry', target({ rel: 'pics/b.jpg' })), true)
  // The whole-folder retry remains distinct from a single-image retry.
  assert.equal(queueJob(queue, null, 1, 'embed-retry', target()), true)
  assert.deepEqual(
    queue.map((job) => job.target?.rel ?? null),
    ['pics/a.jpg', 'pics/b.jpg', null],
  )
})

test('running embedding target suppresses duplicates but allows another target', () => {
  const queue = []
  const running = { rootId: 1, mode: 'embed', phase: 'embed', target: target() }
  assert.equal(queueJob(queue, running, 1, 'embed', target()), false)
  assert.equal(queueJob(queue, running, 1, 'embed-retry', target()), true)
  assert.equal(queueJob(queue, running, 1, 'embed', target({ revision: 2 })), true)
  // clear is not suppressed even while same root is running
  assert.equal(queueJob(queue, running, 1, 'embed-clear', { imageKey: 'space-a' }), true)
  // Non-embed work stays in its own family and is not blocked by queued embedding work.
  assert.equal(queueJob(queue, running, 1, 'update'), true)
  assert.equal(queueJob(queue, running, 1, 'update'), false)
})
