import assert from 'node:assert/strict'
import test from 'node:test'
import { mockIPC } from '@tauri-apps/api/mocks'
import { isProxy, watch } from 'vue'
import './registerSource.mjs'

globalThis.window = { setTimeout, clearTimeout }
const lib = await import('../src/stores/library.ts')
const { favorites, isFavorite, toggleFavorite } = await import('../src/stores/favorites.ts')

const a = { rootId: 1, rel: 'a.jpg' }
const b = { rootId: 2, rel: 'b.jpg' }

function setup(overrides = {}, storage = { getItem: () => null, setItem() {} }) {
  Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: storage })
  favorites.byRoot = {}
  const commands = {
    get_app_info: () => ({ version: 'test', protocolBase: 'imagin://localhost' }),
    list_roots: () => [1, 2, 3].map((id) => ({ id, available: true })),
    list_tags: () => [],
    list_folders: () => [],
    list_favorites: () => [],
    list_favorite_rels: () => [],
    get_images: ({ rootId }) => rootId === 1 ? [a] : [b],
    ...overrides,
  }
  mockIPC((cmd, args) => commands[cmd](args))
}

test('启动与普通刷新只加载当前图库星标，跨库搜索按命中图库去重并复用', async () => {
  const reads = []
  setup({
    list_favorite_rels({ rootId }) {
      reads.push(rootId)
      return rootId === 2 ? [b.rel] : []
    },
    search_images: () => [a, b, { ...b, rel: 'c.jpg' }],
  })
  await lib.bootLibrary()
  await lib.refreshRoots()
  assert.deepEqual(reads, [1])
  lib.library.query = '*.jpg'
  await lib.reloadCurrentView()
  await lib.reloadCurrentView()
  assert.deepEqual(reads, [1, 2])
  assert.ok(isFavorite(2, b.rel))
  assert.equal(isFavorite(2, 'c.jpg'), false)
})

test('搜索结果立即可用，首次点星与尚未返回的星标查询共享读取', async () => {
  const pending = Promise.withResolvers()
  const writes = []
  let reads = 0
  setup({
    list_favorite_rels({ rootId }) {
      if (rootId !== 2) return []
      reads++
      return pending.promise
    },
    search_images: () => [b],
    set_favorite: (args) => writes.push(args),
  })
  await lib.bootLibrary()
  lib.library.query = b.rel
  await lib.reloadCurrentView()
  assert.deepEqual(lib.imageItems.value, [b])
  const toggle = toggleFavorite(2, b.rel)
  pending.resolve([b.rel])
  assert.equal(await toggle, true)
  assert.equal(reads, 1)
  assert.deepEqual(writes, [])
  assert.ok(isFavorite(2, b.rel))
  // 显示实心星标后，第二次点击才取消收藏。
  assert.equal(await toggleFavorite(2, b.rel), false)
  assert.deepEqual(writes, [{ ...b, favorite: false }])
  assert.equal(isFavorite(2, b.rel), false)
})

test('首次点星发现尚未收藏时，仍按点击意图保存', async () => {
  const writes = []
  setup({ set_favorite: (args) => writes.push(args) })
  await lib.bootLibrary()
  assert.equal(await toggleFavorite(2, b.rel), true)
  assert.deepEqual(writes, [{ ...b, favorite: true }])
  assert.ok(isFavorite(2, b.rel))
})

test('收藏快照不逐项代理，整体替换时侧栏计数与网格同步更新', async (t) => {
  let items = [a]
  setup({ list_favorites: () => items })
  await lib.bootLibrary()
  await lib.enterFavorites()
  assert.equal(isProxy(lib.imageItems.value[0]), false)
  assert.strictEqual(lib.imageItems.value, items)
  const sizes = []
  t.after(watch(() => favorites.items.length, (size) => sizes.push(size), { flush: 'sync' }))
  items = []
  await lib.reloadCurrentView()
  assert.deepEqual(sizes, [0])
  assert.strictEqual(lib.imageItems.value, items)
  assert.equal(lib.library.total, 0)
})

test('上次图库偏好读写失败不会中断启动或让新目录显示旧图库图片', async () => {
  setup({}, {
    getItem() { throw new Error('storage unavailable') },
    setItem() { throw new Error('quota exceeded') },
  })
  await lib.bootLibrary()
  assert.equal(lib.library.activeRootId, 1)
  assert.deepEqual(lib.imageItems.value, [a])
  await lib.selectRoot(2)
  assert.equal(lib.library.activeRootId, 2)
  assert.deepEqual(lib.imageItems.value, [b])
})

test('偏好可读但无法写入时，仍按已保存的图库启动', async () => {
  setup({}, {
    getItem: () => '2',
    setItem() { throw new Error('read only') },
  })
  await lib.bootLibrary()
  assert.equal(lib.library.activeRootId, 2)
  assert.deepEqual(lib.imageItems.value, [b])
})

test('导入完成后直接使用登记回执，其他图库读取失败也不会漏掉新图库', async () => {
  const added = { id: 4, path: '/旅行', name: '旅行', available: true }
  let lists = 0
  setup({
    list_roots() {
      if (++lists > 1) throw new Error('暂时无法读取列表')
      return [{ id: 1, available: true }]
    },
    add_root: () => added,
    get_images: ({ rootId }) => [{ rootId, rel: '图.png' }],
  })
  await lib.bootLibrary()
  await lib.addFolder(added.path)
  assert.equal(lists, 1)
  assert.deepEqual(lib.library.roots.map((r) => r.id), [1, 4])
  assert.equal(lib.library.activeRootId, 4)
  assert.equal(lib.imageItems.value[0].rootId, 4)
})

test('移除成功不依赖再次查询所有图库，切换到剩余目录并清空最后一项', async () => {
  let lists = 0
  setup({
    list_roots() {
      if (++lists > 1) throw new Error('暂时无法读取列表')
      return [{ id: 1, available: true }, { id: 2, available: true }]
    },
    remove_root() {},
  })
  await lib.bootLibrary()
  await lib.removeRoot(1, false)
  assert.equal(lib.library.activeRootId, 2)
  assert.deepEqual(lib.imageItems.value, [b])
  await lib.removeRoot(2, false)
  assert.equal(lib.library.activeRootId, null)
  assert.deepEqual(lib.imageItems.value, [])
  assert.equal(lists, 1)
})

test('移除前发出的刷新不能在迟到时重新显示已移除的图库', async () => {
  const pending = Promise.withResolvers()
  const both = [{ id: 1, available: true }, { id: 2, available: true }]
  let reads = 0
  setup({
    list_roots: () => [both, pending.promise][reads++] ?? [both[0]],
    remove_root() {},
  })
  await lib.bootLibrary()
  const slow = lib.refreshRoots()
  await lib.removeRoot(2, false)
  pending.resolve(both)
  await slow
  assert.deepEqual(lib.library.roots.map((r) => r.id), [1])
  assert.deepEqual(lib.imageItems.value, [a])
})

test('连续检测路径时迟到的离线结果不能覆盖新的在线结果', async () => {
  const pending = Promise.withResolvers()
  let reads = 0
  setup({
    list_roots: () => ++reads === 2 ? pending.promise : [{ id: 1, available: true }],
  })
  await lib.bootLibrary()
  const slow = lib.refreshRoots()
  await lib.refreshRoots()
  pending.resolve([{ id: 1, available: false }])
  await slow
  assert.equal(lib.activeRoot.value.available, true)
  assert.deepEqual(lib.imageItems.value, [a])
})

test('连续拖入的文件夹依次处理，前一个登记失败后仍会扫描后一个', async (t) => {
  const { addFolderFlow, addingFolder } = await import('../src/stores/actions.ts')
  const { job } = await import('../src/stores/job.ts')
  const pending = Promise.withResolvers()
  const paths = []
  const starts = []
  t.after(() => {
    job.running = job.progress = null
    job.queue = []
  })
  setup({
    add_root({ path }) {
      paths.push(path)
      if (path === '/first') return pending.promise
      return { id: 4, path, name: 'second', available: true }
    },
    start_cache_job: (params) => starts.push(params),
  })
  await lib.bootLibrary()
  const first = addFolderFlow('/first')
  const second = addFolderFlow('/second')
  await new Promise(setImmediate)
  assert.deepEqual(paths, ['/first'])
  assert.equal(addingFolder.value, true)
  pending.reject(new Error('目录不可用'))
  await Promise.all([first, second])
  assert.deepEqual(paths, ['/first', '/second'])
  assert.equal(addingFolder.value, false)
  assert.deepEqual(starts, [{ rootId: 4, mode: 'update' }])
})

test('移除已生效但清理缓存失败时，保留原错误并立即移除界面中的目录', async () => {
  const failure = { code: 'storageUnavailable' }
  let lists = 0
  setup({
    list_roots() {
      if (++lists > 1) throw new Error('暂时无法读取列表')
      return [{ id: 1, available: true }]
    },
    remove_root() { throw failure },
  })
  await lib.bootLibrary()
  await assert.rejects(lib.removeRoot(1, true), (err) => err === failure)
  assert.equal(lib.library.activeRootId, null)
  assert.deepEqual(lib.library.roots, [])
})

test('后端拒绝移除且刷新也失败时，保留图库和最初的拒绝原因', async () => {
  const failure = { code: 'folderJobRunningCancel' }
  let lists = 0
  setup({
    list_roots() {
      if (++lists > 1) throw new Error('暂时无法读取列表')
      return [{ id: 1, available: true }]
    },
    remove_root() { throw failure },
  })
  await lib.bootLibrary()
  await assert.rejects(lib.removeRoot(1, false), (err) => err === failure)
  assert.equal(lib.library.activeRootId, 1)
  assert.deepEqual(lib.imageItems.value, [a])
})
