/**
 * 灯箱滚轮翻页的纯状态机：
 * - 累积滚动量，每满一档（WHEEL_STEP_PX）折算为一步切换；
 * - 单次事件最多 4 步、待执行队列最多 4 步，避免一次大滚动跳太多；
 * - 步与步之间保持最小间隔，反向滚动或停顿超过阈值后丢弃旧方向未执行的步数。
 * 不依赖 Vue / DOM，定时器与时钟可由调用方注入以便测试。
 */

/** 滚轮切换阈值：鼠标一格通常为 100px，累积到一档切换一张 */
const WHEEL_STEP_PX = 100
const WHEEL_LINE_PX = 40
const WHEEL_PAGE_PX = 800
const WHEEL_IDLE_RESET_MS = 180
const WHEEL_MIN_STEP_INTERVAL_MS = 60
const WHEEL_MAX_STEPS_PER_EVENT = 4
const WHEEL_MAX_PENDING_STEPS = 4

export interface WheelNavigatorOptions {
  /** 尝试按方向切换一张（1 下一张 / -1 上一张）；返回 false 表示已到边界。 */
  navigate: (direction: 1 | -1) => boolean
  /** 当前时间（ms），默认 performance.now() */
  now?: () => number
  /** 定时器调度，默认 window.setTimeout */
  schedule?: (callback: () => void, delayMs: number) => number
  /** 取消调度，默认 window.clearTimeout */
  cancelSchedule?: (handle: number) => void
}

export interface WheelNavigator {
  /** 处理一次滚轮事件；deltaMode 同 WheelEvent.deltaMode（0 像素 / 1 行 / 2 页） */
  handleWheel: (deltaY: number, deltaMode?: number) => void
  /** 取消尚未触发的切换并清空累积状态 */
  dispose: () => void
}

export function normalizeWheelDelta(deltaY: number, deltaMode: number): number {
  if (deltaMode === 1) return deltaY * WHEEL_LINE_PX
  if (deltaMode === 2) return deltaY * WHEEL_PAGE_PX
  return deltaY
}

export function createWheelNavigator(options: WheelNavigatorOptions): WheelNavigator {
  const now = options.now ?? (() => performance.now())
  const schedule =
    options.schedule ?? ((callback, delayMs) => window.setTimeout(callback, delayMs))
  const cancelSchedule =
    options.cancelSchedule ?? ((handle) => window.clearTimeout(handle))

  let wheelDelta = 0
  let wheelDir = 0
  let wheelLastAt = 0
  let wheelPending = 0
  let wheelNavAt = 0
  let timer: number | null = null

  function clearTimer(): void {
    if (timer !== null) {
      cancelSchedule(timer)
      timer = null
    }
  }

  function pump(): void {
    if (wheelPending === 0) return
    const at = now()
    const wait = wheelNavAt + WHEEL_MIN_STEP_INTERVAL_MS - at
    if (wait > 0.5) {
      if (timer === null) {
        timer = schedule(() => {
          timer = null
          pump()
        }, wait)
      }
      return
    }
    const dir = wheelPending > 0 ? 1 : -1
    const remaining = wheelPending - dir
    if (!options.navigate(dir)) {
      wheelPending = 0
      wheelDelta = 0
      return
    }
    wheelPending = remaining
    wheelNavAt = at
    if (wheelPending !== 0 && timer === null) {
      timer = schedule(() => {
        timer = null
        pump()
      }, WHEEL_MIN_STEP_INTERVAL_MS)
    }
  }

  function handleWheel(deltaY: number, deltaMode = 0): void {
    const delta = normalizeWheelDelta(deltaY, deltaMode)
    if (!Number.isFinite(delta) || delta === 0) return
    const at = now()
    const dir = delta > 0 ? 1 : -1
    const reversed = wheelDir !== 0 && dir !== wheelDir
    if (reversed || at - wheelLastAt > WHEEL_IDLE_RESET_MS) {
      wheelDelta = 0
      if (reversed) {
        // 反向滚动时丢弃旧方向尚未执行的步数
        wheelPending = 0
        clearTimer()
      }
    }
    wheelDir = dir
    wheelLastAt = at
    wheelDelta += delta
    const rawSteps = Math.trunc(wheelDelta / WHEEL_STEP_PX)
    if (rawSteps !== 0) {
      wheelDelta -= rawSteps * WHEEL_STEP_PX
      const capped = Math.max(
        -WHEEL_MAX_STEPS_PER_EVENT,
        Math.min(WHEEL_MAX_STEPS_PER_EVENT, rawSteps),
      )
      wheelPending = Math.max(
        -WHEEL_MAX_PENDING_STEPS,
        Math.min(WHEEL_MAX_PENDING_STEPS, wheelPending + capped),
      )
    }
    pump()
  }

  function dispose(): void {
    clearTimer()
    wheelPending = 0
    wheelDelta = 0
    wheelDir = 0
  }

  return { handleWheel, dispose }
}
