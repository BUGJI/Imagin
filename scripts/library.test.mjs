import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'
import { extname } from 'node:path'
import test from 'node:test'
import { mockIPC } from '@tauri-apps/api/mocks'

// 与 Vite 一致，允许 src 内的相对导入省略 .ts；仍运行真实的 store 和 Vue 响应式逻辑。
const source = new URL('../src/', import.meta.url).href
registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.startsWith(source) && specifier.startsWith('.') && !extname(specifier)) {
      return next(specifier.endsWith('/i18n') ? specifier + '/index.ts' : specifier + '.ts', context)
    }
    return next(specifier, context)
  },
})

globalThis.window = { setTimeout, clearTimeout }
Object.defineProperty(globalThis, 'localStorage', {
  configurable: true,
  value: { getItem: () => null, setItem() {} },
})
const lib = await import('../src/stores/library.ts')
const { favorites, loadFavorites, toggleFavorite, loadFavoriteRelsForRoots, clearAllFavorites } =
  await import('../src/stores/favorites.ts')
const { useLightboxTags } = await import('../src/composables/useLightboxTags.ts')
const { library, imageItems, onLibraryChanged, flushLibraryChanges } = lib

const a = { rootId: 1, rel: 'a.jpg' }
const b = { rootId: 2, rel: 'b.jpg' }

test('灯箱按预载范围复用邻图，缩小范围或关闭时取消多余请求', async (t) => {
  const { useLightboxPreload } = await import('../src/composables/useLightboxPreload.ts')
  const requests = []
  const oldImage = globalThis.Image
  globalThis.Image = class {
    constructor() { requests.push(this) }
  }
  t.after(() => {
    if (oldImage) globalThis.Image = oldImage
    else delete globalThis.Image
  })
  const items = Array.from({ length: 5 }, (_, i) => ({
    rootId: 1, rel: i + '.jpg', ext: 'jpg', mtime: 1, size: 100,
  }))
  let radius = 2
  const { preloadNeighbors, markFailed, cancelPreload } =
    useLightboxPreload(() => items, () => 2, () => 1, () => ({ radius, defer: false }))
  const active = () => requests.filter((img) => img.src).map((img) => img.src.split('?')[0].split('/').pop())
  preloadNeighbors()
  assert.deepEqual(active(), ['0.jpg', '1.jpg', '3.jpg', '4.jpg'])
  radius = 1
  preloadNeighbors()
  assert.deepEqual(active(), ['1.jpg', '3.jpg'])
  assert.equal(requests.length, 4)
  radius = 0
  preloadNeighbors()
  assert.deepEqual(active(), [])
  assert.equal(requests.length, 4)
  markFailed(items[1])
  items[3].ext = 'tiff'
  radius = 2
  preloadNeighbors()
  assert.deepEqual(active(), ['0.jpg', '4.jpg'])
  cancelPreload()
  assert.deepEqual(active(), [])
})

test('连续翻页只预载最终位置的邻图，关闭灯箱取消尚未执行的预载', async (t) => {
  const { useLightboxPreload } = await import('../src/composables/useLightboxPreload.ts')
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const started = []
  const oldImage = globalThis.Image
  globalThis.Image = class {
    set src(value) { if (value) started.push(value.split('?')[0].split('/').pop()) }
  }
  t.after(() => {
    if (oldImage) globalThis.Image = oldImage
    else delete globalThis.Image
  })
  const items = Array.from({ length: 30 }, (_, i) => ({
    rootId: 1, rel: i + '.jpg', ext: 'jpg', mtime: 1, size: 100,
  }))
  let at = 0
  const preload = useLightboxPreload(
    () => items, () => at, () => 1, () => ({ radius: 2, defer: true }),
  )
  for (let i = 1; i <= 20; i++) {
    at = i
    preload.preloadNeighbors()
    t.mock.timers.tick(50)
  }
  t.mock.timers.tick(99)
  assert.deepEqual(started, [])
  t.mock.timers.tick(1)
  assert.deepEqual(started, ['18.jpg', '19.jpg', '21.jpg', '22.jpg'])
  at = 25
  preload.preloadNeighbors()
  preload.cancelPreload()
  t.mock.timers.tick(200)
  assert.equal(started.length, 4)
})

function setup(overrides) {
  library.roots = [{ id: 1, available: true }, { id: 2, available: true }]
  library.activeRootId = 1
  library.query = ''
  library.folder = ''
  library.view = 'folder'
  favorites.byRoot = {}
  const commands = {
    list_roots: () => library.roots,
    list_folders: () => [],
    list_tags: () => [],
    list_favorite_rels: () => [],
    list_favorites: () => [],
    get_images: () => [a],
    ...overrides,
  }
  mockIPC((cmd, args) => {
    assert.ok(Object.hasOwn(commands, cmd), '未模拟的命令 ' + cmd)
    return commands[cmd](args)
  })
}

test('非当前根更新时合并刷新跨根搜索，普通目录则不重新查询', async () => {
  let searches = 0
  let reads = 0
  setup({
    search_images: () => (++searches === 1 ? [a] : [a, b]),
    get_images() {
      reads++
      return [a]
    },
  })
  library.query = '*.jpg'
  await lib.reloadCurrentView()
  onLibraryChanged(2)
  onLibraryChanged(2)
  await flushLibraryChanges()
  assert.deepEqual(imageItems.value, [a, b])
  assert.equal(searches, 2)
  await lib.selectFolder('')
  const before = reads
  onLibraryChanged(2)
  await flushLibraryChanges()
  assert.equal(reads, before)
  assert.deepEqual(imageItems.value, [a])
})

test('移除非当前根后清掉该根搜索结果，即使清理缓存时报错', async () => {
  let removed = false
  setup({
    remove_root() {
      removed = true
      throw new Error('缓存清理失败')
    },
    list_roots: () => library.roots.filter((r) => !removed || r.id !== 2),
    search_images: () => removed ? [a] : [a, b],
  })
  await lib.refreshRoots()
  library.query = '*.jpg'
  await lib.reloadCurrentView()
  await assert.rejects(lib.removeRoot(2, true), /缓存清理失败/)
  assert.deepEqual(imageItems.value, [a])
  assert.equal(library.total, 1)
  assert.equal(library.query, '*.jpg')
})

test('离线启动不读取不可用的索引，重新检测后原地恢复目录、图片和收藏', async () => {
  let available = false
  const reads = []
  setup({
    get_app_info: () => ({ protocolBase: 'imagin://localhost', version: 'test' }),
    list_roots: () => [{ id: 1, available }],
    list_folders: () => { reads.push('folders'); return [{ rel: '旅行' }] },
    list_favorites: () => { reads.push('favorites'); return [a] },
    get_images: ({ folder }) => { reads.push(folder); return [a] },
  })
  await lib.bootLibrary()
  assert.deepEqual(reads, [])
  assert.deepEqual(imageItems.value, [])
  available = true
  await lib.refreshRoots()
  assert.deepEqual(imageItems.value, [a])
  assert.deepEqual(library.folders, [{ rel: '旅行' }])
  assert.deepEqual(favorites.items, [a])
  await lib.selectFolder('旅行')
  available = false
  await lib.refreshRoots()
  assert.deepEqual(imageItems.value, [])
  assert.deepEqual(library.folders, [])
  assert.deepEqual(favorites.items, [])
  available = true
  await lib.refreshRoots()
  assert.equal(library.folder, '旅行')
  assert.equal(reads.at(-1), '旅行')
  assert.deepEqual(imageItems.value, [a])
})

test('当前根离线仍可跨库搜索，其他根断开和重连时更新结果', async () => {
  let available = true
  setup({
    list_roots: () => [{ id: 1, available: false }, { id: 2, available }],
    search_images: () => available ? [b] : [],
  })
  library.query = '*.jpg'
  await lib.refreshRoots()
  assert.deepEqual(imageItems.value, [b])
  available = false
  await lib.refreshRoots()
  assert.deepEqual(imageItems.value, [])
  available = true
  await lib.refreshRoots()
  assert.deepEqual(imageItems.value, [b])
  assert.equal(library.query, '*.jpg')
})

test('静默刷新取代未完成的前台查询后，较旧的响应不会改写列表或留下转圈', async () => {
  const old = Promise.withResolvers()
  let reads = 0
  setup({ get_images: () => ++reads === 1 ? old.promise : [b] })
  const first = lib.reloadCurrentView()
  assert.equal(library.loadingImages, true)
  onLibraryChanged(1)
  await flushLibraryChanges()
  old.resolve([a])
  await first
  assert.deepEqual(imageItems.value, [b])
  assert.equal(library.loadingImages, false)
})

test('根目录切换后，旧图库迟到的收藏刷新不能覆盖当前图库', async () => {
  const pending = Promise.withResolvers()
  const started = Promise.withResolvers()
  let toggled = false
  setup({
    set_favorite() { toggled = true },
    list_favorites({ rootId }) {
      if (rootId === 2) return [b]
      if (!toggled) return []
      started.resolve()
      return pending.promise
    },
  })
  await loadFavorites(1)
  const toggle = toggleFavorite(1, a.rel)
  await started.promise
  await loadFavorites(2)
  pending.resolve([a])
  await toggle
  assert.equal(favorites.rootId, 2)
  assert.deepEqual(favorites.items, [b])
})

test('预取和打开收藏共享一次请求，清空收藏后旧数据不能重新出现', async () => {
  const read = Promise.withResolvers()
  let calls = 0
  setup({
    list_favorite_rels() {
      calls++
      return read.promise
    },
    list_favorites: () => [a],
    clear_favorites: () => 1,
  })
  const preload = loadFavoriteRelsForRoots([1])
  const loading = loadFavorites(1)
  await clearAllFavorites(1)
  read.resolve([a.rel])
  await Promise.all([preload, loading])
  assert.equal(calls, 1)
  assert.equal(favorites.byRoot[1].size, 0)
  assert.deepEqual(favorites.items, [])
  assert.equal(favorites.loading, false)
})

test('重新进入收藏会读取数据库，新星标不被更早的查询覆盖', async () => {
  const read = Promise.withResolvers()
  let result = []
  setup({
    list_favorite_rels: () => result,
    set_favorite() {},
  })
  await loadFavorites(1)
  result = [a.rel]
  await loadFavorites(1)
  assert.ok(favorites.byRoot[1].has(a.rel))
  result = read.promise
  const loading = loadFavorites(1)
  await toggleFavorite(1, a.rel)
  read.resolve([a.rel])
  await loading
  assert.equal(favorites.byRoot[1].has(a.rel), false)
})

test('读取标签中或读取失败时不允许覆盖，重试成功后可保存', async () => {
  const read = Promise.withResolvers()
  const writes = []
  let result = read.promise
  setup({
    get_image_tag_names: () => result,
    set_image_tag_names({ names }) {
      writes.push(names)
      return []
    },
  })
  const editor = useLightboxTags(() => a, () => 1)
  const loading = editor.refreshCurrentMeta()
  const earlySave = editor.onTagNamesChange()
  read.reject(new Error('读取失败'))
  await Promise.all([earlySave, loading])
  await editor.onTagNamesChange()
  assert.deepEqual(writes, [])
  result = ['原标签']
  await editor.refreshCurrentMeta()
  assert.deepEqual(editor.tagNames.value, ['原标签'])
  editor.tagNames.value.push('新标签')
  await editor.onTagNamesChange()
  assert.deepEqual(writes, [['原标签', '新标签']])
})

test('跨根快速切换图片，旧标签请求迟到不会覆盖当前标签', async () => {
  const read = Promise.withResolvers()
  setup({ get_image_tag_names: ({ rootId }) => rootId === 1 ? read.promise : ['B'] })
  let current = a
  const editor = useLightboxTags(() => current, () => 1)
  const old = editor.refreshCurrentMeta()
  current = b
  await editor.refreshCurrentMeta()
  read.resolve(['A'])
  await old
  assert.deepEqual(editor.tagNames.value, ['B'])
})

test('合并当前查看的标签后切换到目标标签视图', async () => {
  const { mergeTagsAndSync } = await import('../src/stores/coordinator.ts')
  const { tagState, loadTags } = await import('../src/stores/tags.ts')
  const source = { id: 10, name: '旧标签', count: 1, createdAt: 1 }
  const target = { id: 20, name: '新标签', count: 2, createdAt: 1 }
  let tags = [source, target]
  let mergedArgs = null
  setup({
    list_tags: () => tags,
    merge_tags(args) {
      mergedArgs = args
      tags = [target]
      return target
    },
    list_tag_images: ({ tagId }) => (tagId === 20 ? [a, b] : [a]),
  })
  await loadTags(1)
  await lib.enterTag(10, '旧标签')
  const merged = await mergeTagsAndSync(1, [10], { id: 20 })
  assert.deepEqual(merged, target)
  assert.deepEqual(mergedArgs, {
    rootId: 1,
    sourceIds: [10],
    targetId: 20,
    targetName: null,
  })
  assert.equal(library.view, 'tag')
  assert.equal(library.activeTagId, 20)
  assert.equal(library.activeTagName, '新标签')
  assert.deepEqual(imageItems.value, [a, b])
  assert.deepEqual(
    tagState.tags.map((tag) => tag.id),
    [20],
  )
})

test('合并到当前查看的目标标签后刷新其图片列表', async () => {
  const { mergeTagsAndSync } = await import('../src/stores/coordinator.ts')
  const target = { id: 20, name: '目标', count: 1, createdAt: 1 }
  let images = [a]
  let mergedArgs = null
  const readTags = []
  setup({
    list_tags: () => [target],
    merge_tags(args) {
      mergedArgs = args
      images = [a, b]
      return { ...target, count: 2 }
    },
    list_tag_images: ({ tagId }) => {
      readTags.push(tagId)
      return images
    },
  })
  await lib.enterTag(20, '目标')
  const merged = await mergeTagsAndSync(1, [10], { name: '目标' })
  assert.deepEqual(merged, { ...target, count: 2 })
  assert.deepEqual(mergedArgs, {
    rootId: 1,
    sourceIds: [10],
    targetId: null,
    targetName: '目标',
  })
  assert.equal(library.activeTagId, 20)
  assert.deepEqual(readTags, [20, 20])
  assert.deepEqual(imageItems.value, [a, b])
})

test('合并失败时保持当前标签视图与图片列表不变', async () => {
  const { mergeTagsAndSync } = await import('../src/stores/coordinator.ts')
  const { tagState, loadTags } = await import('../src/stores/tags.ts')
  const source = { id: 10, name: '旧标签', count: 1, createdAt: 1 }
  const target = { id: 20, name: '目标', count: 1, createdAt: 1 }
  let tagReads = 0
  let imageReads = 0
  setup({
    list_tags: () => {
      tagReads++
      return [source, target]
    },
    merge_tags() {
      throw new Error('合并失败')
    },
    list_tag_images: () => {
      imageReads++
      return [a]
    },
  })
  await loadTags(1)
  await lib.enterTag(10, '旧标签')
  const before = imageItems.value
  tagReads = 0
  imageReads = 0

  const merged = await mergeTagsAndSync(1, [10], { id: 20 })
  assert.equal(merged, null)
  assert.equal(library.view, 'tag')
  assert.equal(library.activeTagId, 10)
  assert.equal(library.activeTagName, '旧标签')
  assert.strictEqual(imageItems.value, before)
  assert.equal(tagReads, 0)
  assert.equal(imageReads, 0)
  assert.deepEqual(
    tagState.tags.map((tag) => tag.id),
    [10, 20],
  )
})

test('合并非当前根标签不覆盖当前根标签列表与视图', async () => {
  const { mergeTagsAndSync } = await import('../src/stores/coordinator.ts')
  const { tagState, loadTags } = await import('../src/stores/tags.ts')
  const source = { id: 10, name: '旧标签', count: 1, createdAt: 1 }
  const target = { id: 20, name: '目标', count: 1, createdAt: 1 }
  let tagReads = 0
  let imageReads = 0
  setup({
    list_tags: () => {
      tagReads++
      return [source, target]
    },
    merge_tags() {
      return { id: 21, name: '其他根目标', count: 2, createdAt: 1 }
    },
    list_tag_images: () => {
      imageReads++
      return [a]
    },
  })
  await loadTags(1)
  await lib.enterTag(10, '旧标签')
  const readsBefore = tagReads
  const imageReadsBefore = imageReads
  const before = imageItems.value

  const merged = await mergeTagsAndSync(2, [11], { id: 21 })
  assert.deepEqual(merged, { id: 21, name: '其他根目标', count: 2, createdAt: 1 })
  assert.equal(library.view, 'tag')
  assert.equal(library.activeTagId, 10)
  assert.equal(library.activeTagName, '旧标签')
  assert.strictEqual(imageItems.value, before)
  assert.equal(tagReads, readsBefore)
  assert.equal(imageReads, imageReadsBefore)
  assert.deepEqual(
    tagState.tags.map((tag) => tag.id),
    [10, 20],
  )
})

test('查看源标签并合并到新建名称时切换到新建的目标标签', async () => {
  const { mergeTagsAndSync } = await import('../src/stores/coordinator.ts')
  const { tagState, loadTags } = await import('../src/stores/tags.ts')
  const source = { id: 10, name: '旧标签', count: 1, createdAt: 1 }
  const created = { id: 30, name: '新目标', count: 2, createdAt: 1 }
  let tags = [source]
  let mergedArgs = null
  setup({
    list_tags: () => tags,
    merge_tags(args) {
      mergedArgs = args
      tags = [created]
      return created
    },
    list_tag_images: ({ tagId }) => (tagId === 30 ? [a, b] : [a]),
  })
  await loadTags(1)
  await lib.enterTag(10, '旧标签')

  const merged = await mergeTagsAndSync(1, [10], { name: '新目标' })
  assert.deepEqual(merged, created)
  assert.deepEqual(mergedArgs, {
    rootId: 1,
    sourceIds: [10],
    targetId: null,
    targetName: '新目标',
  })
  assert.equal(library.view, 'tag')
  assert.equal(library.activeTagId, 30)
  assert.equal(library.activeTagName, '新目标')
  assert.deepEqual(imageItems.value, [a, b])
  assert.deepEqual(
    tagState.tags.map((tag) => tag.id),
    [30],
  )
})

test('合并标签不影响无关标签视图的图片列表', async () => {
  const { mergeTagsAndSync } = await import('../src/stores/coordinator.ts')
  const { tagState, loadTags } = await import('../src/stores/tags.ts')
  const source = { id: 10, name: '旧标签', count: 1, createdAt: 1 }
  const target = { id: 20, name: '目标', count: 1, createdAt: 1 }
  const other = { id: 30, name: '其他', count: 1, createdAt: 1 }
  let tags = [source, target, other]
  let imageReads = 0
  setup({
    list_tags: () => tags,
    merge_tags() {
      tags = [target]
      return target
    },
    list_tag_images: ({ tagId }) => {
      imageReads++
      return tagId === 30 ? [b] : [a]
    },
  })
  await loadTags(1)
  await lib.enterTag(30, '其他')
  imageReads = 0

  const merged = await mergeTagsAndSync(1, [10], { id: 20 })
  assert.deepEqual(merged, target)
  assert.equal(library.view, 'tag')
  assert.equal(library.activeTagId, 30)
  assert.equal(library.activeTagName, '其他')
  assert.deepEqual(imageItems.value, [b])
  assert.equal(imageReads, 0)
  assert.deepEqual(
    tagState.tags.map((tag) => tag.id),
    [20],
  )
})

test('普通目录视图下合并标签不切换视图也不重新加载图片', async () => {
  const { mergeTagsAndSync } = await import('../src/stores/coordinator.ts')
  const { loadTags } = await import('../src/stores/tags.ts')
  const source = { id: 10, name: '旧标签', count: 1, createdAt: 1 }
  const target = { id: 20, name: '目标', count: 1, createdAt: 1 }
  let getImagesCalls = 0
  setup({
    list_tags: () => [target],
    merge_tags: () => target,
    get_images: () => {
      getImagesCalls++
      return [a]
    },
  })
  await loadTags(1)
  await lib.reloadCurrentView()
  assert.equal(getImagesCalls, 1)

  const merged = await mergeTagsAndSync(1, [source.id], { id: target.id })
  assert.deepEqual(merged, target)
  assert.equal(library.view, 'folder')
  assert.equal(getImagesCalls, 1)
  assert.deepEqual(imageItems.value, [a])
})

test('更新正在启动时接受的重建请求不会被启动回执丢弃', async () => {
  const { enqueue, job } = await import('../src/stores/job.ts')
  const start = Promise.withResolvers()
  setup({ start_cache_job: () => start.promise })
  assert.equal(enqueue(1, 'update'), true)
  assert.equal(enqueue(1, 'rebuild'), true)
  assert.equal(enqueue(2, 'update'), true)
  start.resolve()
  await new Promise(setImmediate)
  assert.equal(job.running.mode, 'update')
  assert.deepEqual(job.queue, [
    { rootId: 1, mode: 'rebuild' },
    { rootId: 2, mode: 'update' },
  ])
})
