import { computed, type Ref } from 'vue'

import type { ImageItem } from '../api/types'
import { COLUMN_BASE_WIDTH, type ViewMode } from '../stores/preferences'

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
  /** 单张卡片可能的最大高度，用于可见区域二分查找的安全下界 */
  maxH: number
}

/** 开启比例限制时：卡片宽高比限制在约 1:3.3 ~ 3:1 */
const MIN_RATIO = 0.3
const MAX_RATIO = 3
/** 关闭比例限制时仅保留极端保护，避免除零/超高卡片拖垮布局 */
const UNBOUNDED_MIN_RATIO = 0.02
const UNBOUNDED_MAX_RATIO = 50
/** 列数硬上限（对齐 image_browser）：防止缩放极大时列数爆炸 */
export const MAX_COLUMNS = 48

/**
 * 虚拟瀑布流 / 方格布局计算（列宽工作模式对齐 image_browser）：
 * 缩放值越大卡片越小、一行容纳更多列；目标列宽 = 200 / zoom，再按容器宽度实际均分。
 * `capTall` 为真时限制极端宽高比，为假时保持原比例。
 */
export function useMasonry(
  items: Ref<ImageItem[]>,
  mode: Ref<ViewMode>,
  containerWidth: Ref<number>,
  zoom: Ref<number>,
  capTall: Ref<boolean>,
  gap: number,
): { layout: Ref<LayoutResult> } {
  const layout = computed<LayoutResult>(() => {
    const list = items.value
    const width = Math.max(1, containerWidth.value)
    const minRatio = capTall.value ? MIN_RATIO : UNBOUNDED_MIN_RATIO
    const maxRatio = capTall.value ? MAX_RATIO : UNBOUNDED_MAX_RATIO
    const colMin = COLUMN_BASE_WIDTH / Math.max(0.05, zoom.value)
    const cols = Math.min(
      MAX_COLUMNS,
      Math.max(1, Math.floor((width + gap) / (colMin + gap))),
    )
    const colW = (width - gap * (cols - 1)) / cols
    const boxes = new Array<LayoutBox>(list.length)

    if (mode.value === 'grid') {
      const rowH = colW
      for (let i = 0; i < list.length; i++) {
        const row = Math.floor(i / cols)
        const col = i % cols
        boxes[i] = { x: col * (colW + gap), y: row * (rowH + gap), w: colW, h: rowH }
      }
      const rows = Math.ceil(list.length / cols)
      return {
        boxes,
        totalHeight: rows > 0 ? rows * rowH + (rows - 1) * gap : 0,
        cols,
        colW,
        maxH: rowH,
      }
    }

    // 瀑布流：依次放入当前最矮的一列
    const heights = new Array<number>(cols).fill(0)
    for (let i = 0; i < list.length; i++) {
      const item = list[i]!
      let ratio = 1
      if (item.width && item.height && item.width > 0 && item.height > 0) {
        ratio = item.width / item.height
      }
      ratio = Math.min(maxRatio, Math.max(minRatio, ratio))
      const h = Math.round((colW / ratio) * 100) / 100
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
    }
    let max = 0
    for (const h of heights) if (h > max) max = h
    return {
      boxes,
      totalHeight: Math.max(0, max - gap),
      cols,
      colW,
      maxH: colW / minRatio,
    }
  })

  return { layout }
}
