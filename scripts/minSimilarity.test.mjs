import assert from 'node:assert/strict'
import test from 'node:test'

import {
  DEFAULT_MIN_SIMILARITY,
  MIN_SIMILARITY_PRESETS,
  minSimilarityPresetFor,
} from '../src/utils/minSimilarity.ts'

test('min similarity defaults to 0.36 and presets are ordered', () => {
  assert.equal(DEFAULT_MIN_SIMILARITY, 0.36)
  assert.deepEqual(
    MIN_SIMILARITY_PRESETS.map((preset) => [preset.id, preset.value]),
    [
      ['loose', 0.25],
      ['balanced', 0.36],
      ['strict', 0.45],
    ],
  )
})

test('min similarity distinguishes off from zero and maps presets', () => {
  assert.equal(minSimilarityPresetFor(null), 'off')
  assert.equal(minSimilarityPresetFor(undefined), 'off')
  assert.equal(minSimilarityPresetFor(0), 'custom')
  assert.equal(minSimilarityPresetFor(-1), 'custom')
  assert.equal(minSimilarityPresetFor(0.25), 'loose')
  assert.equal(minSimilarityPresetFor(0.36), 'balanced')
  assert.equal(minSimilarityPresetFor(0.4500001), 'strict')
  assert.equal(minSimilarityPresetFor(1), 'custom')
})
