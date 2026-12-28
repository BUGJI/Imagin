import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'
import { extname } from 'node:path'
import { test } from 'node:test'

const source = new URL('../src/', import.meta.url).href
registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.startsWith(source) && specifier.startsWith('.') && !extname(specifier)) {
      return next(specifier.endsWith('/i18n') ? specifier + '/index.ts' : specifier + '.ts', context)
    }
    return next(specifier, context)
  },
})

const { formatBytes, formatDate, formatDuration } = await import('../src/utils/format.ts')
const { setI18nLocale } = await import('../src/i18n/index.ts')

test('formatBytes 处理非法值、单位边界与精度', () => {
  assert.equal(formatBytes(Number.NaN), '-')
  assert.equal(formatBytes(Number.POSITIVE_INFINITY), '-')
  assert.equal(formatBytes(-1), '-')
  assert.equal(formatBytes(0), '0 B')
  assert.equal(formatBytes(1023), '1023 B')
  assert.equal(formatBytes(1024), '1.00 KB')
  assert.equal(formatBytes(1536), '1.50 KB')
  assert.equal(formatBytes(10 * 1024), '10.0 KB')
  assert.equal(formatBytes(100 * 1024), '100 KB')
  assert.equal(formatBytes(1024 ** 2), '1.00 MB')
  assert.equal(formatBytes(1024 ** 3), '1.00 GB')
  assert.equal(formatBytes(1024 ** 4), '1.00 TB')
})

test('formatDate 对空值返回占位符并补零本地时间', () => {
  assert.equal(formatDate(0), '-')
  const date = new Date(2026, 0, 2, 3, 4, 5).getTime()
  assert.equal(formatDate(date), '2026-01-02 03:04')
})

test('formatDuration 按毫秒、秒、分钟格式化并处理进位', () => {
  setI18nLocale('zh-CN')
  assert.equal(formatDuration(-500), '0 ms')
  assert.equal(formatDuration(999), '999 ms')
  assert.equal(formatDuration(1234), '1.2 秒')
  assert.equal(formatDuration(60000), '1 分 0 秒')
  assert.equal(formatDuration(90000), '1 分 30 秒')
  // 舍入后不能出现 60 秒
  assert.equal(formatDuration(59999), '1 分 0 秒')
  assert.equal(formatDuration(119999), '2 分 0 秒')
})
