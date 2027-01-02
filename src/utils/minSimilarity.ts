export const DEFAULT_MIN_SIMILARITY = 0.36

export interface MinSimilarityPreset {
  id: 'loose' | 'balanced' | 'strict'
  value: number
  labelKey: string
}

export const MIN_SIMILARITY_PRESETS: readonly MinSimilarityPreset[] = [
  { id: 'loose', value: 0.25, labelKey: 'embedding.minSimilarityLoose' },
  { id: 'balanced', value: DEFAULT_MIN_SIMILARITY, labelKey: 'embedding.minSimilarityBalanced' },
  { id: 'strict', value: 0.45, labelKey: 'embedding.minSimilarityStrict' },
]

export type MinSimilarityPresetId = MinSimilarityPreset['id'] | 'off' | 'custom'

function round2(value: number): number {
  return Math.round(value * 100) / 100
}

function clampThreshold(value: number): number {
  if (!Number.isFinite(value)) return DEFAULT_MIN_SIMILARITY
  return Math.min(1, Math.max(-1, round2(value)))
}

/** Recommended default threshold for a model; falls back to the shared default. */
export function recommendedMinSimilarity(value: number | null | undefined): number {
  return clampThreshold(typeof value === 'number' ? value : DEFAULT_MIN_SIMILARITY)
}

/**
 * Model-specific preset values centered on the model's recommended threshold.
 * Different models can have very different score distributions, so the
 * balanced preset always follows the model recommendation.
 */
export function minSimilarityPresetsFor(
  recommended: number | null | undefined,
): MinSimilarityPreset[] {
  const balanced = recommendedMinSimilarity(recommended)
  return [
    {
      id: 'loose',
      value: clampThreshold(balanced - 0.1),
      labelKey: 'embedding.minSimilarityLooseValue',
    },
    { id: 'balanced', value: balanced, labelKey: 'embedding.minSimilarityBalancedValue' },
    {
      id: 'strict',
      value: clampThreshold(balanced + 0.1),
      labelKey: 'embedding.minSimilarityStrictValue',
    },
  ]
}

export function minSimilarityPresetFor(
  value: number | null | undefined,
  recommended?: number | null,
): MinSimilarityPresetId {
  if (value == null) return 'off'
  const presets = recommended === undefined ? MIN_SIMILARITY_PRESETS : minSimilarityPresetsFor(recommended)
  const match = presets.find((preset) => Math.abs(preset.value - value) < 1e-6)
  return match?.id ?? 'custom'
}

/** Resolve a preset id to a concrete value for the active model. */
export function minSimilarityValueFor(
  id: Exclude<MinSimilarityPresetId, 'custom'>,
  recommended?: number | null,
): number | null {
  if (id === 'off') return null
  const presets = recommended === undefined ? MIN_SIMILARITY_PRESETS : minSimilarityPresetsFor(recommended)
  return presets.find((preset) => preset.id === id)?.value ?? null
}
