import assert from 'node:assert/strict'
import { test } from 'node:test'

import { buildLayout, findNavigationTarget, findTabbableIndex } from '../src/utils/masonryNav.ts'

const items = (widths) => widths.map(([width, height]) => ({ width, height }))

test('grid layout exposes per-column indexes and handles edge columns', () => {
  const layout = buildLayout(
    items([
      [300, 200],
      [300, 200],
      [300, 200],
      [300, 200],
      [300, 200],
      [300, 200],
    ]),
    true,
    500,
    1,
    true,
    10,
    200,
  )
  assert.equal(layout.cols, 2)
  assert.deepEqual(layout.columns, [
    [0, 2, 4],
    [1, 3, 5],
  ])

  assert.equal(findNavigationTarget(layout, 0, 'ArrowLeft', 400, 10), null)
  assert.equal(findNavigationTarget(layout, 1, 'ArrowRight', 400, 10), null)
  assert.equal(findNavigationTarget(layout, 0, 'ArrowRight', 400, 10), 1)
  assert.equal(findNavigationTarget(layout, 1, 'ArrowLeft', 400, 10), 0)
  assert.equal(findNavigationTarget(layout, 0, 'ArrowUp', 400, 10), null)
  assert.equal(findNavigationTarget(layout, 0, 'ArrowDown', 400, 10), 2)
  assert.equal(findNavigationTarget(layout, 4, 'ArrowDown', 400, 10), null)
  assert.equal(findNavigationTarget(layout, 2, 'Home', 400, 10), 0)
  assert.equal(findNavigationTarget(layout, 0, 'End', 400, 10), 5)

  assert.equal(findNavigationTarget(layout, 0, 'PageDown', 400, 10), 2)
  assert.equal(findNavigationTarget(layout, 2, 'PageUp', 400, 10), 0)
})

test('sparse masonry columns navigate without full scans and preserve tie behavior', () => {
  const colW = 100
  const gap = 10
  const x = (col) => col * (colW + gap)
  const layout = {
    boxes: [
      { x: x(0), y: 0, w: colW, h: 100 }, // 0 col0 center 50
      { x: x(1), y: 0, w: colW, h: 300 }, // 1 col1 center 150
      { x: x(2), y: 0, w: colW, h: 20 }, // 2 col2 center 10
      { x: x(0), y: 110, w: colW, h: 50 }, // 3 col0 center 135
      { x: x(2), y: 110, w: colW, h: 20 }, // 4 col2 center 20
      { x: x(2), y: 140, w: colW, h: 80 }, // 5 col2 center 80
    ],
    totalHeight: 300,
    cols: 4,
    colW,
    maxH: 400,
    columns: [
      [0, 3],
      [1],
      [2, 4, 5],
      [],
    ],
  }

  // 跨列按中心 y 选最近项
  assert.equal(findNavigationTarget(layout, 0, 'ArrowRight', 100, gap), 1)
  assert.equal(findNavigationTarget(layout, 1, 'ArrowLeft', 100, gap), 3)
  // 目标列为空时保持 null
  assert.equal(findNavigationTarget(layout, 2, 'ArrowRight', 100, gap), null)
  assert.equal(findNavigationTarget(layout, 0, 'ArrowLeft', 100, gap), null)

  // 同列上下移动保持原索引顺序
  assert.equal(findNavigationTarget(layout, 2, 'ArrowDown', 100, gap), 4)
  assert.equal(findNavigationTarget(layout, 4, 'ArrowDown', 100, gap), 5)
  assert.equal(findNavigationTarget(layout, 5, 'ArrowUp', 100, gap), 4)
  assert.equal(findNavigationTarget(layout, 2, 'ArrowUp', 100, gap), null)

  // PageDown 选 y 最近项；等距时选择更靠前（更上方/索引更小）的项
  assert.equal(findNavigationTarget(layout, 4, 'PageDown', 100, gap), 5)
  assert.equal(findNavigationTarget(layout, 5, 'PageUp', 100, gap), 2)
})

test('masonry layout indexes every item by column with monotonic y order', () => {
  const source = items([
    [400, 600],
    [400, 200],
    [800, 300],
    [300, 900],
    [1200, 400],
    [500, 500],
    [700, 250],
    [200, 200],
  ])
  const layout = buildLayout(source, false, 500, 1, true, 10, 200)
  assert.equal(layout.cols, 2)
  const all = layout.columns.flat().sort((a, b) => a - b)
  assert.deepEqual(all, source.map((_, index) => index))
  for (const column of layout.columns) {
    for (let i = 1; i < column.length; i++) {
      const prev = layout.boxes[column[i - 1]]
      const cur = layout.boxes[column[i]]
      assert.ok(cur.y > prev.y)
      assert.equal(cur.x, prev.x)
    }
  }
  // 任意卡片上下移动只依赖同列索引
  const firstColumn = layout.columns[0]
  if (firstColumn.length >= 2) {
    assert.equal(
      findNavigationTarget(layout, firstColumn[0], 'ArrowDown', 600, 10),
      firstColumn[1],
    )
  }
})

test('page keys cross cards taller than a page in both directions', () => {
  const layout = buildLayout(items([[200, 900], [200, 200]]), false, 200, 1, true, 10, 200)
  assert.equal(findNavigationTarget(layout, 0, 'PageDown', 350, 10), 1)
  assert.equal(findNavigationTarget(layout, 1, 'PageUp', 350, 10), 0)
  assert.equal(findNavigationTarget(layout, 0, 'PageUp', 350, 10), null)
  assert.equal(findNavigationTarget(layout, 1, 'PageDown', 350, 10), null)
})

test('PageDown reaches a partial last row without moving sideways within the same row', () => {
  const layout = buildLayout(Array(5).fill({}), true, 620, 1, true, 10, 200)
  assert.equal(layout.cols, 3)
  assert.equal(findNavigationTarget(layout, 2, 'PageDown', 400, 10), 4)
  assert.equal(findNavigationTarget(layout, 2, 'ArrowDown', 400, 10), null)
  assert.equal(findNavigationTarget(layout, 3, 'PageDown', 400, 10), null)
  assert.equal(findNavigationTarget(layout, 4, 'PageDown', 400, 10), null)
})

test('masonry scan bound matches actual rounded heights with and without ratio caps', () => {
  const tall = buildLayout(items([[200, 900], [200, 200]]), false, 200, 1, true, 10, 200)
  assert.equal(tall.maxH, 666.67)
  const wide = buildLayout(items([[900, 100], [2000, 100]]), false, 200, 1, false, 10, 200)
  assert.equal(wide.maxH, 22.22)
})

test('Tab prefers visible cards over both preloaded buffers and retains visible focus', () => {
  const entries = [
    { index: 10, strict: false },
    { index: 12, strict: true },
    { index: 13, strict: true },
    { index: 15, strict: false },
  ]
  for (const previous of [0, 10, 15]) assert.equal(findTabbableIndex(entries, previous), 12)
  assert.equal(findTabbableIndex(entries, 13), 13)
  assert.equal(findTabbableIndex(entries.slice(0, 1), 0), 10)
  assert.equal(findTabbableIndex([], 3), 3)
})
