import assert from 'node:assert/strict'
import { test } from 'node:test'

import { imageKey, imageVersionKey, origImageVersion } from '../src/utils/imageKey.ts'

const item = (overrides = {}) => ({
  rootId: 3,
  rel: '风景/山 1.png',
  name: '山 1.png',
  ext: 'png',
  size: 1024,
  mtime: 1000,
  mtimeRemNs: 123456,
  width: 800,
  height: 600,
  hasThumb: true,
  thumbVersion: 7,
  ...overrides,
})

test('imageKey uses the item root id when present and falls back for search results', () => {
  assert.equal(imageKey(item(), 9), '3:风景/山 1.png')
  assert.equal(imageKey(item({ rootId: undefined }), 9), '9:风景/山 1.png')
})

test('imageVersionKey changes with file version, thumb state and thumbnail rebuild', () => {
  const base = imageVersionKey(item(), 9)
  assert.equal(base, '3:风景/山 1.png:1000:123456:1024:1:7')
  assert.notEqual(imageVersionKey(item({ mtime: 1001 }), 9), base)
  assert.notEqual(imageVersionKey(item({ mtimeRemNs: 123457 }), 9), base)
  assert.notEqual(imageVersionKey(item({ size: 2048 }), 9), base)
  assert.notEqual(imageVersionKey(item({ hasThumb: false }), 9), base)
  assert.notEqual(imageVersionKey(item({ thumbVersion: 8 }), 9), base)
})

test('origImageVersion changes with mtime, sub-millisecond remainder and size', () => {
  const base = origImageVersion(item())
  assert.equal(base, '1000-123456-1024')
  assert.notEqual(origImageVersion(item({ mtime: 1001 })), base)
  assert.notEqual(origImageVersion(item({ mtimeRemNs: 123457 })), base)
  assert.notEqual(origImageVersion(item({ size: 2048 })), base)
})
