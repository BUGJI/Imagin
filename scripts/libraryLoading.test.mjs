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
