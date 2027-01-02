export const DEFAULT_MIN_SIMILARITY = 0.36

export const MIN_SIMILARITY_PRESETS = [
  { id: 'loose', value: 0.25, labelKey: 'embedding.minSimilarityLoose' },
  { id: 'balanced', value: DEFAULT_MIN_SIMILARITY, labelKey: 'embedding.minSimilarityBalanced' },
  { id: 'strict', value: 0.45, labelKey: 'embedding.minSimilarityStrict' },
] as const

export type MinSimilarityPresetId = (typeof MIN_SIMILARITY_PRESETS)[number]['id'] | 'off' | 'custom'

export function minSimilarityPresetFor(value: number | null | undefined): MinSimilarityPresetId {
  if (value == null) return 'off'
  const match = MIN_SIMILARITY_PRESETS.find((preset) => Math.abs(preset.value - value) < 1e-6)
  return match?.id ?? 'custom'
}