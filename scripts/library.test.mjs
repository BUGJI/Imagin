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
