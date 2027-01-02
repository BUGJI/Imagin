import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import path, { extname } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'

// 与 Vite 一致，允许 src 内的相对导入省略 .ts，并解析目录 index.ts
const sourceUrl = new URL('../src/', import.meta.url).href
registerHooks({
  resolve(specifier, context, next) {
    if (
      context.parentURL?.startsWith(sourceUrl) &&
      specifier.startsWith('.') &&
      !extname(specifier)
    ) {
      return next(specifier.endsWith('/i18n') ? specifier + '/index.ts' : specifier + '.ts', context)
    }
    return next(specifier, context)
  },
})

const { default: zhCN } = await import('../src/i18n/locales/zh-CN.ts')
const { default: enUS } = await import('../src/i18n/locales/en-US.ts')
const { i18n, resolveLocale, setI18nLocale, t, tp } = await import('../src/i18n/index.ts')
const { getSettingsSearchIndex, searchSettings } = await import(
  '../src/components/settings/catalog.ts'
)

const CJK = /[\u3400-\u9fff]/

function flatten(value, prefix = '', out = new Map()) {
  if (Array.isArray(value)) {
    out.set(prefix, value)
    return out
  }
  if (value && typeof value === 'object') {
    for (const [key, child] of Object.entries(value)) {
      flatten(child, prefix ? `${prefix}.${key}` : key, out)
    }
    return out
  }
  out.set(prefix, value)
  return out
}

function hasMessage(tree, key) {
  let node = tree
  for (const part of key.split('.')) {
    if (!node || typeof node !== 'object' || !(part in node)) return false
    node = node[part]
  }
  return true
}

function walk(dir, out = []) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name)
    if (entry.isDirectory()) walk(full, out)
    else if (/\.(vue|ts)$/.test(entry.name)) out.push(full)
  }
  return out
}

const srcDir = fileURLToPath(new URL('../src/', import.meta.url))
const sourceFiles = walk(srcDir).filter(
  (file) => !file.split(path.sep).join('/').includes('/i18n/locales/'),
)

test('中英文语言包结构与键完全一致', () => {
  const zh = flatten(zhCN)
  const en = flatten(enUS)
  for (const key of zh.keys()) {
    assert.ok(en.has(key), `英文语言包缺少键：${key}`)
  }
  for (const key of en.keys()) {
    assert.ok(zh.has(key), `中文语言包缺少键：${key}`)
  }
  for (const [key, zhValue] of zh) {
    const enValue = en.get(key)
    if (Array.isArray(zhValue)) {
      assert.ok(Array.isArray(enValue), `键 ${key} 在中英文中的类型不一致`)
      assert.ok(zhValue.length > 0 && enValue.length > 0, `键 ${key} 的关键词数组为空`)
      assert.ok(
        zhValue.every((item) => typeof item === 'string' && item.length > 0),
        `中文键 ${key} 含空字符串`,
      )
      assert.ok(
        enValue.every((item) => typeof item === 'string' && item.length > 0),
        `英文键 ${key} 含空字符串`,
      )
    } else {
      assert.equal(typeof zhValue, 'string', `中文键 ${key} 不是字符串`)
      assert.equal(typeof enValue, 'string', `英文键 ${key} 不是字符串`)
      assert.ok(zhValue.length > 0, `中文键 ${key} 为空`)
      assert.ok(enValue.length > 0, `英文键 ${key} 为空`)
    }
  }
})

test('英文语言包除语言自称外不包含中文字符', () => {
  for (const [key, value] of flatten(enUS)) {
    if (key === 'settings.interface.languageZhCN') continue
    if (typeof value === 'string') {
      assert.ok(!CJK.test(value), `英文键 ${key} 含中文：${value}`)
    } else {
      for (const item of value) {
        assert.ok(!CJK.test(item), `英文键 ${key} 含中文：${item}`)
      }
    }
  }
})

test('源码中引用的静态文案键在两种语言中都存在', () => {
  const refs = new Map()
  const callRe = /(?<![A-Za-z0-9_$])(?:t|tp|te)\(\s*['"]([A-Za-z0-9_.-]+)['"]/g
  const keypathRe = /keypath="([A-Za-z0-9_.-]+)"/g
  for (const file of sourceFiles) {
    const source = readFileSync(file, 'utf8')
    for (const match of source.matchAll(callRe)) refs.set(match[1], file)
    for (const match of source.matchAll(keypathRe)) refs.set(match[1], file)
  }
  assert.ok(refs.size > 100, '未扫描到足够的文案引用')
  for (const [key, file] of refs) {
    const rel = path.relative(srcDir, file)
    assert.ok(hasMessage(zhCN, key), `中文语言包缺少键 ${key}（${rel}）`)
    assert.ok(hasMessage(enUS, key), `英文语言包缺少键 ${key}（${rel}）`)
  }
})

test('界面源码除语言包外不残留中文文案', () => {
  const leftovers = []
  for (const file of sourceFiles) {
    const lines = readFileSync(file, 'utf8').split(/\r?\n/)
    lines.forEach((line, index) => {
      if (!CJK.test(line)) return
      const trimmed = line.trim()
      if (
        trimmed.startsWith('//') ||
        trimmed.startsWith('*') ||
        trimmed.startsWith('/*') ||
        trimmed.startsWith('<!--')
      ) {
        return
      }
      const stripped = line
        .replace(/\/\*.*?\*\//g, '')
        .replace(/<!--.*?-->/g, '')
        .replace(/(^|[^:])\/\/.*$/g, '')
      if (!CJK.test(stripped)) return
      if (/console\.(error|warn|log|info)/.test(line)) return
      leftovers.push(`${path.relative(srcDir, file)}:${index + 1}: ${trimmed}`)
    })
  }
  assert.deepEqual(leftovers, [], `发现未迁移的中文文案：\n${leftovers.join('\n')}`)
})

test('动态拼接的文案键在中英文语言包中都存在', () => {
  const dynamicKeys = [
    ...['ocr', 'ocr-rebuild', 'ocr-clear', 'embed', 'embed-retry', 'embed-rebuild', 'embed-clear'].map(
      (mode) => `jobs.modes.${mode}`,
    ),
    ...['filename', 'ocr', 'both'].map((match) => `ocr.match.${match}`),
    ...['update', 'rebuild', 'scan-cache', 'clean'].flatMap((mode) => [
      `jobs.modes.${mode}`,
      `settings.cachePage.started.${mode}`,
    ]),
    ...['release', 'inApp'].map((mode) => `update.modes.${mode}`),
    ...['startup', 'hourly', 'every3h', 'every6h', 'every12h', 'daily', 'weekly', 'monthly'].map(
      (interval) => `update.intervals.${interval}`,
    ),
    ...['manual', 'name', 'addedAt', 'imageCount', 'recent'].map((sort) => `rootManager.sort.${sort}`),
    ...['blue', 'teal', 'clay', 'graphite'].map((id) => `settings.theme.accents.${id}`),
    'settings.dev.filterTriangle',
    'settings.dev.filterCatmullrom',
    'settings.dev.filterLanczos3',
    ...['appearance', 'browse', 'library'].map((group) => `settings.groups.${group}`),
    ...[
      'theme',
      'interface',
      'folders',
      'grid',
      'card',
      'lightbox',
      'shortcuts',
      'cache',
      'ocr',
      'embedding',
      'favorites',
      'tags',
      'dev-options',
      'about',
    ].map((page) => `settings.pages.${page}`),
    ...['lightbox', 'gallery'].map((group) => `shortcuts.groups.${group}`),
  ]
  for (const key of dynamicKeys) {
    assert.ok(hasMessage(zhCN, key), `中文语言包缺少动态键 ${key}`)
    assert.ok(hasMessage(enUS, key), `英文语言包缺少动态键 ${key}`)
  }
})

test('设置搜索索引在中英文下都有完整且可用的条目', () => {
  try {
    for (const locale of ['zh-CN', 'en-US']) {
      setI18nLocale(locale)
      const index = getSettingsSearchIndex()
      assert.ok(index.length >= 40)
      for (const entry of index) {
        assert.ok(entry.label && !entry.label.startsWith('settings.search.'), `缺少文案：${entry.key}`)
        assert.ok(entry.keywords && entry.keywords.length > 0, `缺少关键词：${entry.key}`)
      }
    }

    setI18nLocale('en-US')
    const dark = searchSettings('dark').map((result) => result.entry.key)
    assert.equal(searchSettings('NAS')[0]?.entry.label, 'Preload nearby originals')
    assert.equal(searchSettings('lightbox prefetch')[0]?.entry.section, 'dev-options')
    assert.ok(dark.includes('theme'))
    assert.ok(dark.includes('darkDefaultBlack'))
    assert.equal(searchSettings('dark')[0]?.pageLabel, 'Theme')

    const language = searchSettings('language').map((result) => result.entry.key)
    assert.ok(language.includes('language'))
    assert.equal(searchSettings('language')[0]?.pageLabel, 'Interface')

    const thumb = searchSettings('thumbnail').map((result) => result.entry.key)
    assert.ok(thumb.includes('thumbWidth'))
    assert.ok(thumb.includes('thumbQuality'))

    const shortcuts = searchSettings('Ctrl+F').map((result) => result.entry.key)
    assert.ok(shortcuts.includes('shortcut-gallery-focus-search'))

    setI18nLocale('zh-CN')
    assert.equal(searchSettings('NAS')[0]?.entry.label, '预载相邻原图')
    assert.deepEqual(searchSettings('lightbox prefetch'), [])
    const zhDark = searchSettings('深色').map((result) => result.entry.key)
    assert.ok(zhDark.includes('theme'))
    assert.ok(t('settings.title') === '设置')
  } finally {
    setI18nLocale('zh-CN')
  }
})

test('语言偏好解析：显式优先，跟随系统时中文系统用中文其余用英文', () => {
  assert.equal(i18n.global.locale.value, 'zh-CN')
  assert.equal(t('settings.interface.languageSystem'), '跟随系统')
  assert.equal(resolveLocale('system', 'zh-CN'), 'zh-CN')
  assert.equal(resolveLocale('system', 'zh-TW'), 'zh-CN')
  assert.equal(resolveLocale('system', 'en-US'), 'en-US')
  assert.equal(resolveLocale('system', 'ja-JP'), 'en-US')
  assert.equal(resolveLocale('zh-CN', 'en-US'), 'zh-CN')
  assert.equal(resolveLocale('en-US', 'zh-CN'), 'en-US')
})

test('英文单复数按数量选择正确形式', () => {
  try {
    setI18nLocale('en-US')
    assert.equal(tp('common.imageCount', 1), '1 image')
    assert.equal(tp('common.imageCount', 2), '2 images')
    assert.equal(tp('toolbar.searchCount', 1), '1 search result')
    assert.equal(tp('toolbar.searchCount', 3), '3 search results')
    assert.equal(tp('common.imageCount', 2, { unused: true }), '2 images')
    assert.equal(tp('settings.tagsPage.merged', 1, { name: 'X' }), 'Merged 1 tag into "X"')
    assert.equal(tp('settings.tagsPage.merged', 2, { name: 'X' }), 'Merged 2 tags into "X"')
    assert.equal(
      tp('settings.tagsPage.mergeSummary', 1, { name: '风景' }),
      'Merge 1 tag into "风景"',
    )
    assert.equal(
      tp('settings.tagsPage.mergeSummary', 3, { name: 'X' }),
      'Merge 3 tags into "X"',
    )
    assert.equal(tp('settings.tagsPage.selectedCount', 1), '1 selected')
    assert.equal(tp('settings.tagsPage.selectedCount', 2), '2 selected')
    setI18nLocale('zh-CN')
    assert.equal(
      tp('settings.tagsPage.mergeSummary', 1, { name: '风景' }),
      '将把 1 个标签合并为「风景」',
    )
    assert.equal(
      tp('settings.tagsPage.mergeSummary', 2, { name: '风景' }),
      '将把 2 个标签合并为「风景」',
    )
    assert.equal(tp('settings.tagsPage.merged', 1, { name: '风景' }), '已合并 1 个标签为「风景」')
    assert.equal(tp('settings.tagsPage.merged', 2, { name: '风景' }), '已合并 2 个标签为「风景」')
    assert.equal(tp('settings.tagsPage.selectedCount', 1), '1 个已选择')
    assert.equal(tp('settings.tagsPage.selectedCount', 2), '2 个已选择')
    assert.equal(tp('common.imageCount', 1), '1 张')
    assert.equal(tp('common.imageCount', 2), '2 张')
  } finally {
    setI18nLocale('zh-CN')
  }
})
