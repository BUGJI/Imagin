import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import path, { extname } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'

// 与 Vite 一致，允许 src 内的相对导入省略 .ts，并解析目录 index.ts
const source = new URL('../src/', import.meta.url).href
registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.startsWith(source) && specifier.startsWith('.') && !extname(specifier)) {
      return next(specifier.endsWith('/i18n') ? specifier + '/index.ts' : specifier + '.ts', context)
    }
    return next(specifier, context)
  },
})

const {
  SETTINGS_GROUP_IDS,
  SETTINGS_PAGES,
  getSettingsSearchIndex,
  searchSettings,
} = await import('../src/components/settings/catalog.ts')
const { SHORTCUTS } = await import('../src/components/settings/shortcuts.ts')
const { SETTINGS } = await import('../src/types/settings.ts')

const SETTINGS_SEARCH_INDEX = getSettingsSearchIndex()
const SETTINGS_GROUPS = Object.fromEntries(SETTINGS_GROUP_IDS.map((id) => [id, id]))

/** 仅内部使用、不出现在设置面板里的键 */
const INTERNAL_KEYS = new Set(['rootOrder', 'rootPinned', 'rootAliases', 'rootRecent'])

test('设置搜索索引覆盖全部界面设置项且不含内部键', () => {
  const keys = SETTINGS_SEARCH_INDEX.map((entry) => entry.key)
  assert.equal(new Set(keys).size, keys.length, '索引中存在重复键')

  for (const key of Object.keys(SETTINGS)) {
    if (INTERNAL_KEYS.has(key)) {
      assert.ok(!keys.includes(key), `内部键不应出现在搜索索引：${key}`)
    } else {
      assert.ok(keys.includes(key), `搜索索引缺少设置：${key}`)
    }
  }

  for (const entry of SETTINGS_SEARCH_INDEX) {
    const page = SETTINGS_PAGES[entry.section]
    assert.ok(page, `设置 ${entry.key} 指向了未知页面：${entry.section}`)
    if (page.group !== null) {
      assert.ok(page.group in SETTINGS_GROUPS, `页面 ${entry.section} 指向了未知分组`)
    }
  }
})

test('每个搜索索引项都在设置页面中标记了 setting-key', () => {
  const dir = fileURLToPath(new URL('../src/components/settings', import.meta.url))
  const marked = new Set()
  let shortcutRowsBound = false
  for (const file of readdirSync(dir).filter((name) => name.endsWith('.vue'))) {
    const source = readFileSync(path.join(dir, file), 'utf8')
    for (const match of source.matchAll(/setting-key="([^"]+)"/g)) marked.add(match[1])
    if (file === 'ShortcutsPage.vue' && source.includes(':setting-key="item.id"')) {
      shortcutRowsBound = true
    }
  }
  assert.ok(shortcutRowsBound, '快捷键速查行应通过 :setting-key="item.id" 绑定到设置行')
  for (const item of SHORTCUTS) marked.add(item.id)
  for (const entry of SETTINGS_SEARCH_INDEX) {
    assert.ok(marked.has(entry.key), `${entry.label}（${entry.key}）缺少 setting-key 标记`)
  }
})

test('快捷键速查条目可被设置搜索找到', () => {
  const focus = searchSettings('Ctrl+F')[0]
  assert.equal(focus?.entry.key, 'shortcut-gallery-focus-search')
  assert.equal(focus?.pageLabel, '快捷键')
  assert.equal(focus?.groupLabel, '图片浏览')

  const copyPath = searchSettings('复制完整路径').map((result) => result.entry.key)
  assert.ok(copyPath.includes('shortcut-lightbox-copy-path'))
  assert.ok(copyPath.includes('shortcut-gallery-copy-path'))

  const pageDown = searchSettings('PageDown').map((result) => result.entry.key)
  assert.ok(pageDown.includes('shortcut-gallery-page'))

  const zoom = searchSettings('缩放').map((result) => result.entry.key)
  assert.ok(zoom.includes('shortcut-lightbox-zoom-in'))
  assert.ok(zoom.includes('shortcut-lightbox-reset'))
})

test('按常用别名可以搜到对应设置', () => {
  const dark = searchSettings('深色').map((result) => result.entry.key)
  assert.ok(dark.includes('theme'))
  assert.ok(dark.includes('darkDefaultBlack'))

  const thumb = searchSettings('缩略图').map((result) => result.entry.key)
  assert.ok(thumb.includes('thumbWidth'))
  assert.ok(thumb.includes('thumbQuality'))

  const ext = searchSettings('后缀').map((result) => result.entry.key)
  assert.ok(ext.includes('cardExtMode'))
})

test('排除隐藏文件夹已归入文件夹与侧栏页并可被搜索到', () => {
  const entry = SETTINGS_SEARCH_INDEX.find((item) => item.key === 'scanExcludeHidden')
  assert.equal(entry?.section, 'folders')

  const results = searchSettings('隐藏文件夹')
  assert.equal(results[0]?.entry.key, 'scanExcludeHidden')
  assert.equal(results[0]?.pageLabel, '文件夹与侧栏')
  assert.equal(results[0]?.groupLabel, '图库管理')
})

test('导航和搜索共用同一份有序目录，每个页面只出现一次', async () => {
  const { createSettingsNav } = await import('../src/components/settings/nav.ts')
  const nav = createSettingsNav()
  assert.deepEqual(nav.map((group) => group.children.map((item) => item.key)), [
    ['theme', 'interface'],
    ['grid', 'card', 'lightbox', 'shortcuts'],
    ['folders', 'favorites', 'tags', 'cache', 'ocr', 'embedding'],
    ['dev-options', 'about'],
  ])
  assert.deepEqual(nav.flatMap((group) => group.children.map((item) => item.key)).sort(),
    Object.keys(SETTINGS_PAGES).sort())
  for (const group of nav) {
    for (const item of group.children) {
      assert.equal(SETTINGS_PAGES[item.key].group, group.label ? group.id : null)
    }
  }
  assert.equal(searchSettings('卡片缩放')[0]?.groupLabel, '图片浏览')
  assert.equal(searchSettings('格式角标')[0]?.groupLabel, '图片浏览')
  assert.equal(searchSettings('缩略图质量')[0]?.groupLabel, '图库管理')
})

test('OCR 模型管理和识别参数均有设置入口', () => {
  assert.equal(searchSettings('模型下载')[0]?.entry.key, 'ocrEnabled')
  assert.equal(searchSettings('最低置信度')[0]?.entry.section, 'ocr')
  assert.equal(searchSettings('OCR 并发')[0]?.entry.key, 'ocrThreads')
})

test('灯箱原图预载默认前后各两张，位于灯箱页并可按磁盘和预加载关键词找到', () => {
  assert.deepEqual(SETTINGS.lightboxPreloadRadius, {
    type: 'number', default: 2, min: 0, max: 2, precision: 0,
  })
  const result = searchSettings('灯箱 预加载')[0]
  assert.equal(result?.entry.key, 'lightboxPreloadRadius')
  assert.equal(result?.entry.section, 'lightbox')
  assert.equal(searchSettings('NAS')[0]?.entry.key, 'lightboxPreloadRadius')

  const defer = SETTINGS_SEARCH_INDEX.find((item) => item.key === 'lightboxDeferPreload')
  assert.equal(defer?.section, 'lightbox')
})

test('卡片比例限制位于网格页并可被长图关键词搜索到', () => {
  assert.equal(SETTINGS.imageTallCap.type, 'bool')
  assert.equal(SETTINGS.imageTallCap.default, true)
  const entry = SETTINGS_SEARCH_INDEX.find((item) => item.key === 'imageTallCap')
  assert.equal(entry?.section, 'grid')
  assert.equal(searchSettings('长图')[0]?.entry.key, 'imageTallCap')
})

test('同时索引图片数位于语义搜图页且不再出现在开发者选项', () => {
  const entry = SETTINGS_SEARCH_INDEX.find((item) => item.key === 'embeddingConcurrency')
  assert.equal(entry?.section, 'embedding')
  assert.equal(entry?.label, '同时索引图片数')
  const result = searchSettings('同时索引图片数')[0]
  assert.equal(result?.entry.key, 'embeddingConcurrency')
  assert.equal(result?.pageLabel, 'AI 语义搜图')
  // 旧关键词仍可命中，避免用户沿用旧说法时搜不到
  const legacy = searchSettings('同时处理图片数')[0]
  assert.equal(legacy?.entry.key, 'embeddingConcurrency')
  assert.equal(legacy?.pageLabel, 'AI 语义搜图')
})

test('检索质量验证工具位于开发者选项且默认关闭', () => {
  assert.equal(SETTINGS.embeddingVerificationTools.type, 'bool')
  assert.equal(SETTINGS.embeddingVerificationTools.default, false)
  const entry = SETTINGS_SEARCH_INDEX.find((item) => item.key === 'embeddingVerificationTools')
  assert.equal(entry?.section, 'dev-options')
  assert.equal(searchSettings('导入质量验证')[0]?.entry.key, 'embeddingVerificationTools')
})

test('快捷键页可搜到灯箱 Ctrl+C 复制行为设置', () => {
  const entry = SETTINGS_SEARCH_INDEX.find((item) => item.key === 'lightboxCopyAction')
  assert.equal(entry?.section, 'shortcuts')

  const results = searchSettings('快捷键')
  assert.ok(results.some((result) => result.entry.key === 'lightboxCopyAction'))

  const copy = searchSettings('复制图片内容')
  assert.equal(copy[0]?.entry.key, 'lightboxCopyAction')
  assert.equal(copy[0]?.pageLabel, '快捷键')
  assert.equal(copy[0]?.groupLabel, '图片浏览')
})

test('支持页面名、多词组合与空查询', () => {
  assert.deepEqual(searchSettings('   '), [])
  assert.deepEqual(searchSettings('不存在的设置项xyz'), [])

  const lightbox = searchSettings('灯箱').map((result) => result.entry.key)
  assert.ok(lightbox.includes('lightboxWheelAction'))
  assert.ok(lightbox.includes('lightboxZoomMax'))

  const zoomMax = searchSettings('缩放 最大').map((result) => result.entry.key)
  assert.ok(zoomMax.includes('zoomMax'))
  assert.ok(zoomMax.includes('lightboxZoomMax'))
  assert.ok(!zoomMax.includes('thumbWidth'))

  const appearance = searchSettings('外观').map((result) => result.entry.section)
  assert.ok(appearance.includes('theme'))
  assert.ok(appearance.includes('interface'))
})

test('自动检查更新设置位于关于页并可被更新相关关键词搜索到', () => {
  assert.equal(SETTINGS.autoCheckUpdates.type, 'bool')
  assert.equal(SETTINGS.autoCheckUpdates.default, true)

  const entry = SETTINGS_SEARCH_INDEX.find((item) => item.key === 'autoCheckUpdates')
  assert.equal(entry?.section, 'about')
  assert.equal(entry?.label, '自动检查更新')

  const update = searchSettings('自动更新').map((result) => result.entry.key)
  assert.ok(update.includes('autoCheckUpdates'))
  const release = searchSettings('Release')
  assert.equal(release[0]?.entry.key, 'autoCheckUpdates')
  assert.equal(release[0]?.pageLabel, '关于')
})

test('检测时机包含全部周期选项并可被相关关键词搜索到', () => {
  assert.equal(SETTINGS.updateCheckInterval.type, 'enum')
  assert.equal(SETTINGS.updateCheckInterval.default, 'daily')
  assert.deepEqual(SETTINGS.updateCheckInterval.values, [
    'startup',
    'hourly',
    'every3h',
    'every6h',
    'every12h',
    'daily',
    'weekly',
    'monthly',
  ])

  const entry = SETTINGS_SEARCH_INDEX.find((item) => item.key === 'updateCheckInterval')
  assert.equal(entry?.section, 'about')
  assert.equal(entry?.label, '检测时机')

  const timing = searchSettings('检测时机').map((result) => result.entry.key)
  assert.ok(timing.includes('updateCheckInterval'))
  const hourly = searchSettings('每小时').map((result) => result.entry.key)
  assert.ok(hourly.includes('updateCheckInterval'))
})

test('更新方式支持跳转发布页与应用内更新二选一', () => {
  assert.equal(SETTINGS.updateMode.type, 'enum')
  assert.equal(SETTINGS.updateMode.default, 'release')
  assert.deepEqual(SETTINGS.updateMode.values, ['release', 'inApp'])

  const entry = SETTINGS_SEARCH_INDEX.find((item) => item.key === 'updateMode')
  assert.equal(entry?.section, 'about')
  assert.equal(entry?.label, '更新方式')

  const inApp = searchSettings('应用内更新').map((result) => result.entry.key)
  assert.ok(inApp.includes('updateMode'))
  const releasePage = searchSettings('发布页').map((result) => result.entry.key)
  assert.ok(releasePage.includes('updateMode'))
})

test('关闭行为设置包含三档选项并可被托盘等关键词搜索到', () => {
  assert.deepEqual(SETTINGS.closeBehavior.values, ['ask', 'close', 'minimizeToTray'])
  assert.equal(SETTINGS.closeBehavior.default, 'ask')

  const entry = SETTINGS_SEARCH_INDEX.find((item) => item.key === 'closeBehavior')
  assert.equal(entry?.section, 'interface')
  assert.equal(entry?.label, '关闭主窗口时')

  const tray = searchSettings('托盘')
  assert.equal(tray[0]?.entry.key, 'closeBehavior')
  assert.equal(tray[0]?.pageLabel, '界面')
  assert.equal(tray[0]?.groupLabel, '外观')

  const resident = searchSettings('常驻').map((result) => result.entry.key)
  assert.ok(resident.includes('closeBehavior'))
})

test('记住窗口状态默认开启并可通过窗口相关关键词搜索到', () => {
  assert.equal(SETTINGS.rememberWindowState.type, 'bool')
  assert.equal(SETTINGS.rememberWindowState.default, true)

  const entry = SETTINGS_SEARCH_INDEX.find((item) => item.key === 'rememberWindowState')
  assert.equal(entry?.section, 'interface')
  assert.equal(entry?.label, '记住窗口状态')

  const window = searchSettings('窗口位置').map((result) => result.entry.key)
  assert.ok(window.includes('rememberWindowState'))
  const maximize = searchSettings('最大化').map((result) => result.entry.key)
  assert.ok(maximize.includes('rememberWindowState'))

  const result = searchSettings('记住窗口状态')[0]
  assert.equal(result?.entry.key, 'rememberWindowState')
  assert.equal(result?.pageLabel, '界面')
  assert.equal(result?.groupLabel, '外观')
})
