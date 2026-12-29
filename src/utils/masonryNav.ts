export interface LayoutBox {
  x: number
  y: number
  w: number
  h: number
}

export interface LayoutResult {
  boxes: LayoutBox[]
  totalHeight: number
  cols: number
  colW: number
  /** 卡片实际最大高度，用于可见区域二分查找的安全下界 */
  maxH: number
  /** 每列按 y / index 递增的 item index 列表，用于键盘导航定位 */
  columns: number[][]
}

/** 开启比例限制时：卡片宽高比限制在约 1:3.3 ~ 3:1 */
const MIN_RATIO = 0.3
const MAX_RATIO = 3
/** 关闭比例限制时仅保留极端保护，避免除零/超高卡片拖垮布局 */
const UNBOUNDED_MIN_RATIO = 0.02
const UNBOUNDED_MAX_RATIO = 50
/** 列数硬上限（对齐 image_browser）：防止缩放极大时列数爆炸 */
export const MAX_COLUMNS = 48

export interface MasonryItemLike {
  width: number | null
  height: number | null
}

export function buildLayout(
  items: ReadonlyArray<MasonryItemLike>,
  grid: boolean,
  containerWidth: number,
  zoom: number,
  capTall: boolean,
  gap: number,
  colBaseWidth: number,
): LayoutResult {
  const width = Math.max(1, containerWidth)
  const minRatio = capTall ? MIN_RATIO : UNBOUNDED_MIN_RATIO
  const maxRatio = capTall ? MAX_RATIO : UNBOUNDED_MAX_RATIO
  const colMin = colBaseWidth / Math.max(0.05, zoom)
  const cols = Math.min(MAX_COLUMNS, Math.max(1, Math.floor((width + gap) / (colMin + gap))))
  const colW = (width - gap * (cols - 1)) / cols
  const boxes = new Array<LayoutBox>(items.length)
  const columns: number[][] = Array.from({ length: cols }, () => [])

  if (grid) {
    const rowH = colW
    for (let i = 0; i < items.length; i++) {
      const row = Math.floor(i / cols)
      const col = i % cols
      boxes[i] = { x: col * (colW + gap), y: row * (rowH + gap), w: colW, h: rowH }
      columns[col]!.push(i)
    }
    const rows = Math.ceil(items.length / cols)
    return {
      boxes,
      totalHeight: rows > 0 ? rows * rowH + (rows - 1) * gap : 0,
      cols,
      colW,
      maxH: rowH,
      columns,
    }
  }

  // 瀑布流：依次放入当前最矮的一列
  const heights = new Array<number>(cols).fill(0)
  let maxH = 0
  for (let i = 0; i < items.length; i++) {
    const item = items[i]!
    let ratio = 1
    if (item.width && item.height && item.width > 0 && item.height > 0) {
      ratio = item.width / item.height
    }
    ratio = Math.min(maxRatio, Math.max(minRatio, ratio))
    const h = Math.round((colW / ratio) * 100) / 100
    // 直接记录取整后的高度，避免滚动时按极端长图的理论上限回扫。
    if (h > maxH) maxH = h
    let col = 0
    let min = heights[0]!
    for (let c = 1; c < cols; c++) {
      if (heights[c]! < min - 0.01) {
        min = heights[c]!
        col = c
      }
    }
    boxes[i] = { x: col * (colW + gap), y: heights[col]!, w: colW, h }
    heights[col] = heights[col]! + h + gap
    columns[col]!.push(i)
  }
  let max = 0
  for (const h of heights) if (h > max) max = h
  return {
    boxes,
    totalHeight: Math.max(0, max - gap),
    cols,
    colW,
    maxH,
    columns,
  }
}

/** 优先保留视口内的焦点；预加载区的卡片不应让 Tab 把视口滚回去。 */
export function findTabbableIndex(
  entries: ReadonlyArray<{ index: number; strict: boolean }>,
  focusIndex: number,
): number {
  let firstVisible: number | undefined
  for (const entry of entries) {
    if (!entry.strict) continue
    if (entry.index === focusIndex) return focusIndex
    firstVisible ??= entry.index
  }
  return firstVisible ?? entries[0]?.index ?? focusIndex
}

function lowerBound(
  ids: ReadonlyArray<number>,
  boxes: ReadonlyArray<LayoutBox>,
  valueOf: (box: LayoutBox) => number,
  target: number,
): number {
  let lo = 0
  let hi = ids.length
  while (lo < hi) {
    const mid = (lo + hi) >> 1
    if (valueOf(boxes[ids[mid]!]!) < target) lo = mid + 1
    else hi = mid
  }
  return lo
}

function closestInColumn(
  layout: LayoutResult,
  col: number,
  target: number,
  valueOf: (box: LayoutBox) => number,
  accept?: (box: LayoutBox) => boolean,
): number {
  const ids = layout.columns[col]
  if (!ids || ids.length === 0) return -1
  const pos = lowerBound(ids, layout.boxes, valueOf, target)
  let best = -1
  let bestDist = Infinity
  // 先检查较小 y 的候选，距离相同时保持旧逻辑选择更靠前（更上方）的项
  for (const candidatePos of [pos - 1, pos]) {
    if (candidatePos < 0 || candidatePos >= ids.length) continue
    const index = ids[candidatePos]!
    const box = layout.boxes[index]!
    if (accept && !accept(box)) continue
    const dist = Math.abs(valueOf(box) - target)
    if (dist < bestDist) {
      bestDist = dist
      best = index
    }
  }
  return best
}

/** 根据几何位置计算方向键 / Home / End / PageUp / PageDown 应移动到的卡片索引。 */
export function findNavigationTarget(
  layout: LayoutResult,
  index: number,
  key: string,
  viewportHeight: number,
  gap: number,
): number | null {
  const { boxes, cols, colW, columns } = layout
  const box = boxes[index]
  if (!box) return null
  const count = boxes.length
  if (key === 'Home') return 0
  if (key === 'End') return count - 1

  const col = Math.round(box.x / (colW + gap))
  if (col < 0 || col >= cols) return null

  if (key === 'ArrowLeft' || key === 'ArrowRight') {
    const targetCol = col + (key === 'ArrowLeft' ? -1 : 1)
    if (targetCol < 0 || targetCol >= cols) return null
    const best = closestInColumn(layout, targetCol, box.y + box.h / 2, (b) => b.y + b.h / 2)
    return best >= 0 ? best : null
  }

  if (key === 'ArrowUp' || key === 'ArrowDown') {
    const ids = columns[col]
    if (!ids || ids.length === 0) return null
    // 同列内 item index 递增，二分定位当前项后直接取相邻项（不扫描整列/全量）
    let lo = 0
    let hi = ids.length
    while (lo < hi) {
      const mid = (lo + hi) >> 1
      if (ids[mid]! < index) lo = mid + 1
      else hi = mid
    }
    if (lo >= ids.length || ids[lo] !== index) return null
    if (key === 'ArrowDown') return lo + 1 < ids.length ? ids[lo + 1]! : null
    return lo > 0 ? ids[lo - 1]! : null
  }

  if (key === 'PageUp' || key === 'PageDown') {
    const down = key === 'PageDown'
    const targetY = box.y + (down ? 1 : -1) * viewportHeight * 0.85
    // 只比较翻页方向上的候选，防止超高卡片反复选中自己。
    const pageInColumn = (c: number) =>
      closestInColumn(layout, c, targetY, (b) => b.y, (b) => down ? b.y > box.y : b.y < box.y)
    const best = pageInColumn(col)
    if (best >= 0) return best
    // 本列已到底、末行仍有更低的卡片时，优先选择最近的相邻列。
    if (down && boxes[count - 1]!.y > box.y) {
      for (let offset = 1; offset < cols; offset++) {
        for (const c of [col - offset, col + offset]) {
          const candidate = pageInColumn(c)
          if (candidate >= 0) return candidate
        }
      }
    }
    return null
  }

  return null
}
