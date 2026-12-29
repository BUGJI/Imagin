import assert from 'node:assert/strict'
import { test } from 'node:test'
import './registerSource.mjs'

const { useLightboxPreload } = await import('../src/composables/useLightboxPreload.ts')

function setup(t, count) {
  const items = Array.from({ length: count }, (_, i) => ({
    rootId: 1, rel: i + '.jpg', ext: 'jpg', mtime: 1, mtimeRemNs: 0, size: 100,
    hasThumb: true, thumbVersion: 1,
  }))
  const requests = []
  const previous = globalThis.Image
  globalThis.Image = class {
    constructor() { requests.push(this) }
  }
  t.after(() => {
    if (previous) globalThis.Image = previous
    else delete globalThis.Image
  })

  let index = 0
  const preload = useLightboxPreload(
    () => items, () => index, () => 1, () => ({ radius: 2, defer: false }),
  )
  function move(to) {
    index = to
    preload.preloadNeighbors()
  }
  return { ...preload, items, requests, move }
}

test('连续切图复用刚进入前台的在途请求，离开范围或关闭时释放', (t) => {
  const { move, requests, cancelPreload } = setup(t, 100)
  const active = () => requests.filter((img) => img.src)
  move(0)
  assert.equal(requests.length, 2)
  for (let i = 1; i < 100; i++) {
    const next = active().find((img) => img.src.includes('/' + i + '.jpg?'))
    assert.ok(next)
    const url = next.src
    move(i)
    assert.equal(next.src, url)
    assert.ok(active().length <= 5) // 当前图已在途时额外保留，前后仍各 2 张
  }
  assert.equal(requests.length, 100)
  assert.equal(active().length, 3)
  cancelPreload()
  assert.equal(active().length, 0)
})

test('缩略图重建不重复预载相同原图，文件版本或根目录变化时重新请求', (t) => {
  const { move, items, requests } = setup(t, 2)
  move(0)
  const initial = requests[0].src
  items[1].thumbVersion++
  move(0)
  assert.equal(requests.length, 1)
  assert.equal(requests[0].src, initial)
  items[1].mtimeRemNs++
  move(0)
  assert.equal(requests[0].src, '')
  assert.notEqual(requests[1].src, initial)
  items[1].rootId = 2
  move(0)
  assert.equal(requests[1].src, '')
  assert.match(requests[2].src, /\/2\/orig\/1\.jpg\?/)
})

test('跳过失败版本和不支持的格式，缓存重建后允许重新尝试', (t) => {
  const { move, items, requests, isFailed, markFailed } = setup(t, 3)
  items[2].ext = 'tiff'
  markFailed(items[1])
  move(0)
  assert.equal(requests.length, 0)
  items[1].thumbVersion++
  assert.equal(isFailed(items[1]), false)
  move(0)
  assert.equal(requests.length, 1)
  assert.match(requests[0].src, /\/orig\/1\.jpg\?/)
})
