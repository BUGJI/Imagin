import { computed, watch } from 'vue'

import { t } from '../i18n'
import { useSetting } from './settings'

export type ThemeMode = 'light' | 'dark' | 'black'

export interface AccentPreset {
  id: string
  /** 亮色模式下的唯一强调色 */
  light: string
  /** 暗色 / 纯黑模式下的唯一强调色 */
  dark: string
  /** 亮色强调色上的文字色 */
  lightInk: string
  /** 暗色强调色上的文字色 */
  darkInk: string
}

/** 全屏同一时刻只使用一个强调色；其余界面一律走中性灰阶。 */
export const ACCENT_PRESETS: AccentPreset[] = [
  { id: 'blue', light: '#2f5fd0', dark: '#8ab0ff', lightInk: '#ffffff', darkInk: '#0b1220' },
  { id: 'teal', light: '#1f6f68', dark: '#7cc7bd', lightInk: '#ffffff', darkInk: '#0a1f1c' },
  { id: 'clay', light: '#94581f', dark: '#d8a36b', lightInk: '#ffffff', darkInk: '#201408' },
  { id: 'graphite', light: '#3f4652', dark: '#aeb8c6', lightInk: '#ffffff', darkInk: '#11151b' },
]

/** 强调色预设的显示名称（随界面语言变化） */
export function accentPresetLabel(id: string): string {
  return t(`settings.theme.accents.${id}`)
}

export const DEFAULT_ACCENT_ID = 'blue'

interface ResolvedAccent {
  accent: string
  ink: string
}

interface Hsl {
  h: number
  s: number
  l: number
}

function normalizeHex(value: string): string | null {
  const raw = value.trim().toLowerCase()
  if (/^#[0-9a-f]{6}$/.test(raw)) return raw
  if (/^#[0-9a-f]{3}$/.test(raw)) {
    return `#${raw[1]}${raw[1]}${raw[2]}${raw[2]}${raw[3]}${raw[3]}`
  }
  return null
}

/** 强调色取值：预设 id 或 #rrggbb，其余回退默认预设 */
function normalizeAccentSelection(value: string): string {
  const raw = value.trim()
  if (normalizeHex(raw)) return raw
  return ACCENT_PRESETS.some((preset) => preset.id === raw) ? raw : DEFAULT_ACCENT_ID
}

/** 未保存过主题时跟随系统配色（亮色 / 暗色） */
function systemTheme(): ThemeMode {
  return window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark'
}

function hexToRgb(hex: string): [number, number, number] {
  return [
    parseInt(hex.slice(1, 3), 16),
    parseInt(hex.slice(3, 5), 16),
    parseInt(hex.slice(5, 7), 16),
  ]
}

function hexToHsl(hex: string): Hsl {
  const [r255, g255, b255] = hexToRgb(hex)
  const r = r255 / 255
  const g = g255 / 255
  const b = b255 / 255
  const max = Math.max(r, g, b)
  const min = Math.min(r, g, b)
  const l = (max + min) / 2
  if (max === min) return { h: 0, s: 0, l }

  const d = max - min
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min)
  let h: number
  if (max === r) h = (g - b) / d + (g < b ? 6 : 0)
  else if (max === g) h = (b - r) / d + 2
  else h = (r - g) / d + 4
  return { h: h * 60, s, l }
}

function hslToHex(h: number, s: number, l: number): string {
  const hue = ((h % 360) + 360) % 360
  const c = (1 - Math.abs(2 * l - 1)) * s
  const x = c * (1 - Math.abs(((hue / 60) % 2) - 1))
  const m = l - c / 2
  let r = 0
  let g = 0
  let b = 0
  if (hue < 60) {
    r = c
    g = x
  } else if (hue < 120) {
    r = x
    g = c
  } else if (hue < 180) {
    g = c
    b = x
  } else if (hue < 240) {
    g = x
    b = c
  } else if (hue < 300) {
    r = x
    b = c
  } else {
    r = c
    b = x
  }
  const toHex = (value: number): string =>
    Math.round((value + m) * 255)
      .toString(16)
      .padStart(2, '0')
  return `#${toHex(r)}${toHex(g)}${toHex(b)}`
}

function relativeLuminance(hex: string): number {
  const channels = hexToRgb(hex).map((value) => {
    const v = value / 255
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4
  })
  return 0.2126 * channels[0]! + 0.7152 * channels[1]! + 0.0722 * channels[2]!
}

function readableInk(background: string): string {
  const lum = relativeLuminance(background)
  const onWhite = 1.05 / (lum + 0.05)
  const onInk = (lum + 0.05) / 0.055
  return onWhite >= onInk ? '#ffffff' : '#111111'
}

function hexToRgba(hex: string, alpha: number): string {
  const [r, g, b] = hexToRgb(hex)
  return `rgba(${r}, ${g}, ${b}, ${alpha})`
}

/**
 * 将自定义颜色映射为当前明暗主题下可读的单一强调色：
 * 限制饱和度与明度范围，避免霓虹色，同时保证文字对比度。
 */
function deriveAccent(hex: string, dark: boolean): ResolvedAccent {
  const { h, s, l } = hexToHsl(hex)
  const sat = Math.min(s, 0.68)
  const accentL = dark ? Math.min(0.78, Math.max(0.58, l)) : Math.min(0.44, Math.max(0.3, l))
  const accent = hslToHex(h, sat, accentL)
  return { accent, ink: readableInk(accent) }
}

function resolveAccent(selection: string, dark: boolean): ResolvedAccent {
  const hex = normalizeHex(selection)
  if (hex) return deriveAccent(hex, dark)
  const preset = ACCENT_PRESETS.find((item) => item.id === selection) ?? ACCENT_PRESETS[0]!
  return {
    accent: dark ? preset.dark : preset.light,
    ink: dark ? preset.darkInk : preset.lightInk,
  }
}

export const theme = useSetting('theme', { default: systemTheme() })
/** 暗色默认使用纯黑：开启后主界面切到暗色时进入 black */
export const darkDefaultBlack = useSetting('darkDefaultBlack')
export const isDark = computed(() => theme.value !== 'light')
export const accentColor = useSetting('accentColor', { normalize: normalizeAccentSelection })
export const isCustomAccent = computed(() => normalizeHex(accentColor.value) !== null)

/** 设置页取色器当前显示的颜色：预设跟随明暗主题，自定义颜色保留原始选择 */
export const currentAccentHex = computed(() => {
  const hex = normalizeHex(accentColor.value)
  if (hex) return hex
  return resolveAccent(accentColor.value, isDark.value).accent
})

export const accentDisplayName = computed(() => {
  const hex = normalizeHex(accentColor.value)
  if (hex) return t('settings.theme.customName', { hex: hex.slice(1).toUpperCase() })
  const preset = ACCENT_PRESETS.find((item) => item.id === accentColor.value) ?? ACCENT_PRESETS[0]!
  return accentPresetLabel(preset.id)
})

function applyAccentColor(): void {
  const root = document.documentElement
  const current = resolveAccent(accentColor.value, isDark.value)
  const bright = resolveAccent(accentColor.value, true)
  root.style.setProperty('--accent', current.accent)
  root.style.setProperty('--accent-contrast', current.ink)
  root.style.setProperty('--accent-soft', hexToRgba(current.accent, isDark.value ? 0.14 : 0.09))
  // 灯箱始终是深色背景，固定使用提亮版本
  root.style.setProperty('--accent-bright', bright.accent)
}

export function applyTheme(): void {
  const root = document.documentElement
  root.dataset.theme = theme.value
  root.classList.toggle('dark', isDark.value)
  root.style.colorScheme = isDark.value ? 'dark' : 'light'
  applyAccentColor()
}

export function setTheme(mode: ThemeMode): void {
  theme.value = mode
}

export function toggleTheme(): void {
  if (isDark.value) {
    setTheme('light')
  } else {
    setTheme(darkDefaultBlack.value ? 'black' : 'dark')
  }
}

export function setAccentColor(value: string): void {
  accentColor.value = normalizeAccentSelection(value)
}

export function resetAccentColor(): void {
  accentColor.value = DEFAULT_ACCENT_ID
}

watch(theme, () => applyTheme())
watch(accentColor, () => applyAccentColor())
