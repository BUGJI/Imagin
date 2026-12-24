import { ref, watch, type Ref } from 'vue'

export interface LightboxTransformOptions {
  imgRef: Ref<HTMLImageElement | null>
  stageRef: Ref<HTMLDivElement | null>
  /** 允许的最小缩放值 */
  zoomMin: Ref<number>
  /** 允许的最大缩放值（已保证不小于 zoomMin） */
  zoomMax: Ref<number>
}

/**
 * 灯箱缩放与拖动平移状态：
 * - 以中心为锚点缩放，放大后拖动并限制在可视范围内；
 * - 缩放上下限变化（开发者选项）时把当前缩放收敛回允许范围。
 */
export function useLightboxTransform(options: LightboxTransformOptions) {
  const { imgRef, stageRef, zoomMin, zoomMax } = options

  const scale = ref(1)
  const tx = ref(0)
  const ty = ref(0)
  const dragging = ref(false)
  const baseW = ref(0)
  const baseH = ref(0)

  let dragPointerId = -1
  let dragStartX = 0
  let dragStartY = 0
  let dragStartTx = 0
  let dragStartTy = 0

  /** 重置视图时的缩放值：适配窗口（1×），但收敛到当前允许范围 */
  function fitScale(): number {
    return Math.min(Math.max(1, zoomMin.value), zoomMax.value)
  }

  function clampPan(): void {
    if (scale.value <= 1.0001) {
      tx.value = 0
      ty.value = 0
      return
    }
    const stage = stageRef.value
    // 信息面板展开 / 窗口缩放会改变图片的基础显示尺寸，优先读取实时尺寸
    const img = imgRef.value
    const w = img && img.clientWidth > 0 ? img.clientWidth : baseW.value
    const h = img && img.clientHeight > 0 ? img.clientHeight : baseH.value
    if (!stage || w <= 0 || h <= 0) return
    const rect = stage.getBoundingClientRect()
    const maxX = Math.max(0, (w * scale.value - rect.width) / 2)
    const maxY = Math.max(0, (h * scale.value - rect.height) / 2)
    tx.value = Math.min(maxX, Math.max(-maxX, tx.value))
    ty.value = Math.min(maxY, Math.max(-maxY, ty.value))
  }

  /** 复位缩放与平移并中止拖动（切换图片、双击、按 0 或适应窗口时调用） */
  function resetTransform(): void {
    scale.value = fitScale()
    tx.value = 0
    ty.value = 0
    dragging.value = false
    dragPointerId = -1
  }

  function setBaseSize(width: number, height: number): void {
    baseW.value = width
    baseH.value = height
  }

  /** 以中心为锚点按倍率缩放（对齐 image_browser） */
  function applyZoom(factor: number): void {
    const next = Math.min(zoomMax.value, Math.max(zoomMin.value, scale.value * factor))
    if (Math.abs(next - scale.value) < 0.0001) return
    scale.value = next
    clampPan()
  }

  function zoomBy(factor: number): void {
    applyZoom(factor)
  }

  function onPointerDown(event: PointerEvent): void {
    if (event.button !== 0 || scale.value <= 1.001) return
    dragging.value = true
    dragPointerId = event.pointerId
    dragStartX = event.clientX
    dragStartY = event.clientY
    dragStartTx = tx.value
    dragStartTy = ty.value
    ;(event.currentTarget as HTMLElement).setPointerCapture(event.pointerId)
  }

  function onPointerMove(event: PointerEvent): void {
    if (!dragging.value || event.pointerId !== dragPointerId) return
    tx.value = dragStartTx + (event.clientX - dragStartX)
    ty.value = dragStartTy + (event.clientY - dragStartY)
    clampPan()
  }

  function onPointerUp(event: PointerEvent): void {
    if (event.pointerId !== dragPointerId) return
    dragging.value = false
    dragPointerId = -1
  }

  // 开发者选项中的灯箱缩放参数变化时，把当前缩放收敛回允许范围
  watch([zoomMin, zoomMax], () => {
    const clamped = Math.min(zoomMax.value, Math.max(zoomMin.value, scale.value))
    if (Math.abs(clamped - scale.value) > 0.0001) {
      scale.value = clamped
      clampPan()
    }
  })

  return {
    scale,
    tx,
    ty,
    dragging,
    clampPan,
    resetTransform,
    setBaseSize,
    zoomBy,
    onPointerDown,
    onPointerMove,
    onPointerUp,
  }
}
