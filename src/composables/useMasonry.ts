import { computed, type Ref } from 'vue'

import type { ImageItem } from '../api/types'
import { COLUMN_BASE_WIDTH, type ViewMode } from '../stores/preferences'
import {
  buildLayout,
  type LayoutBox,
  type LayoutResult,
  MAX_COLUMNS,
} from '../utils/masonryNav'

export type { LayoutBox, LayoutResult }
export { MAX_COLUMNS }

/**
 * 虚拟瀑布流 / 方格布局计算（列宽工作模式对齐 image_browser）：
 * 缩放值越大卡片越小、一行容纳更多列；目标列宽 = 200 / zoom，再按容器宽度实际均分。
 * `capTall` 为真时限制极端宽高比，为假时保持原比例。
 * 布局结果附带每列 item 索引，供键盘导航 O(log N) 定位。
 */
export function useMasonry(
  items: Ref<ImageItem[]>,
  mode: Ref<ViewMode>,
  containerWidth: Ref<number>,
  zoom: Ref<number>,
  capTall: Ref<boolean>,
  gap: number,
): { layout: Ref<LayoutResult> } {
  const layout = computed<LayoutResult>(() =>
    buildLayout(
      items.value,
      mode.value === 'grid',
      containerWidth.value,
      zoom.value,
      capTall.value,
      gap,
      COLUMN_BASE_WIDTH,
    ),
  )

  return { layout }
}
