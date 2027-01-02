import assert from 'node:assert/strict'
import test from 'node:test'

import {
  DEFAULT_MIN_SIMILARITY,
  MIN_SIMILARITY_PRESETS,
  minSimilarityPresetFor,
  minSimilarityPresetsFor,
  minSimilarityValueFor,
  recommendedMinSimilarity,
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

test('per-model recommended threshold drives presets independently per model', () => {
  assert.equal(recommendedMinSimilarity(undefined), DEFAULT_MIN_SIMILARITY)
  assert.equal(recommendedMinSimilarity(Number.NaN), DEFAULT_MIN_SIMILARITY)
  assert.equal(recommendedMinSimilarity(0.42), 0.42)
  assert.equal(recommendedMinSimilarity(1.5), 1)

  assert.deepEqual(
    minSimilarityPresetsFor(0.42).map((preset) => [preset.id, preset.value]),
    [
      ['loose', 0.32],
      ['balanced', 0.42],
      ['strict', 0.52],
    ],
  )
  assert.deepEqual(
    minSimilarityPresetsFor(0.3).map((preset) => [preset.id, preset.value]),
    [
      ['loose', 0.2],
      ['balanced', 0.3],
      ['strict', 0.4],
    ],
  )
  // Clamped at the similarity bounds.
  assert.deepEqual(
    minSimilarityPresetsFor(0.95).map((preset) => preset.value),
    [0.85, 0.95, 1],
  )

  assert.equal(minSimilarityPresetFor(0.42, 0.42), 'balanced')
  assert.equal(minSimilarityPresetFor(0.36, 0.42), 'custom')
  assert.equal(minSimilarityPresetFor(0.3, 0.3), 'balanced')
  assert.equal(minSimilarityPresetFor(null, 0.42), 'off')
  assert.equal(minSimilarityValueFor('balanced', 0.42), 0.42)
  assert.equal(minSimilarityValueFor('loose', 0.3), 0.2)
  assert.equal(minSimilarityValueFor('off', 0.42), null)
})
