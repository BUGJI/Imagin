import assert from 'node:assert/strict'
import { test } from 'node:test'

import { createWheelNavigator, normalizeWheelDelta } from '../src/utils/wheelNav.ts'

/** 可控时钟 + 定时器，模拟滚轮节奏（不依赖真实计时） */
function createClock() {
  // 从非零时刻起步，模拟浏览器 performance.now() 已运行一段时间
  let now = 1000
  let nextId = 1
  const timers = new Map()
  const schedule = (callback, delayMs) => {
    const id = nextId++
    timers.set(id, { at: now + delayMs, callback })
    return id
  }
  const cancelSchedule = (id) => {
    timers.delete(id)
  }
  const advance = (ms) => {
    const target = now + ms
    for (;;) {
      let due = null
      for (const [id, timer] of timers) {
        if (timer.at <= target && (due === null || timer.at < due.timer.at)) {
          due = { id, timer }
        }
      }
      if (due === null) break
      timers.delete(due.id)
      now = due.timer.at
      due.timer.callback()
    }
    now = target
  }
  return { now: () => now, schedule, cancelSchedule, advance, pending: () => timers.size }
}

function setup(navigateImpl = () => true) {
  const clock = createClock()
  const calls = []
  const navigator = createWheelNavigator({
    navigate: (direction) => {
      calls.push(direction)
      return navigateImpl(direction, calls.length)
    },
    now: clock.now,
    schedule: clock.schedule,
    cancelSchedule: clock.cancelSchedule,
  })
  return { navigator, clock, calls }
}

test('normalizeWheelDelta converts line and page modes to pixels', () => {
  assert.equal(normalizeWheelDelta(12, 0), 12)
  assert.equal(normalizeWheelDelta(3, 1), 120)
  assert.equal(normalizeWheelDelta(0.5, 2), 400)
  assert.ok(Number.isNaN(normalizeWheelDelta(Number.NaN, 0)))
})

test('accumulates small deltas and carries the remainder to the next step', () => {
  const { navigator, calls, clock } = setup()
  navigator.handleWheel(40)
  navigator.handleWheel(40)
  assert.deepEqual(calls, [])
  navigator.handleWheel(40) // 120px → 1 step，余 20px
  assert.deepEqual(calls, [1])
  clock.advance(60)
  navigator.handleWheel(80) // 20 + 80 → 再 1 步
  assert.deepEqual(calls, [1, 1])
})

test('caps steps per event and pumps the rest at the minimum interval', () => {
  const { navigator, calls, clock } = setup()
  navigator.handleWheel(450) // 4 步上限
  assert.deepEqual(calls, [1])
  assert.equal(clock.pending(), 1)
  clock.advance(59)
  assert.deepEqual(calls, [1])
  clock.advance(1)
  assert.deepEqual(calls, [1, 1])
  clock.advance(60)
  assert.deepEqual(calls, [1, 1, 1])
  clock.advance(60)
  assert.deepEqual(calls, [1, 1, 1, 1])
  assert.equal(clock.pending(), 0)
  clock.advance(1000)
  assert.deepEqual(calls, [1, 1, 1, 1])
})

test('navigates backward for negative deltas', () => {
  const { navigator, calls, clock } = setup()
  navigator.handleWheel(-200)
  assert.deepEqual(calls, [-1])
  clock.advance(60)
  assert.deepEqual(calls, [-1, -1])
})

test('stops pumping at the boundary and resets pending steps', () => {
  const { navigator, calls, clock } = setup(() => false)
  navigator.handleWheel(450)
  assert.deepEqual(calls, [1])
  assert.equal(clock.pending(), 0)
  clock.advance(500)
  assert.deepEqual(calls, [1])
  // 到边界后反向滚动仍可立即尝试
  navigator.handleWheel(-100)
  assert.deepEqual(calls, [1, -1])
})

test('reversing direction discards queued steps from the old direction', () => {
  const { navigator, calls, clock } = setup()
  navigator.handleWheel(450) // 立即 1 步，剩余 3 步排队
  assert.deepEqual(calls, [1])
  assert.equal(clock.pending(), 1)
  navigator.handleWheel(-100) // 反向：丢弃旧方向排队步数，-1 受最小间隔约束
  assert.deepEqual(calls, [1])
  assert.equal(clock.pending(), 1)
  clock.advance(60)
  assert.deepEqual(calls, [1, -1])
  clock.advance(1000)
  assert.deepEqual(calls, [1, -1])
})

test('an idle gap clears the accumulated remainder before the next step', () => {
  const { navigator, calls, clock } = setup()
  navigator.handleWheel(40)
  clock.advance(200) // 超过空闲重置阈值
  navigator.handleWheel(60)
  assert.deepEqual(calls, [])
  navigator.handleWheel(40)
  assert.deepEqual(calls, [1])
})

test('line-mode deltas are converted before accumulating', () => {
  const { navigator, calls } = setup()
  navigator.handleWheel(3, 1) // 3 行 = 120px → 1 步
  assert.deepEqual(calls, [1])
})

test('ignores zero and non-finite deltas', () => {
  const { navigator, calls, clock } = setup()
  navigator.handleWheel(0)
  navigator.handleWheel(Number.NaN)
  navigator.handleWheel(Number.POSITIVE_INFINITY)
  assert.deepEqual(calls, [])
  assert.equal(clock.pending(), 0)
})

test('dispose cancels scheduled steps', () => {
  const { navigator, calls, clock } = setup()
  navigator.handleWheel(450)
  assert.deepEqual(calls, [1])
  navigator.dispose()
  assert.equal(clock.pending(), 0)
  clock.advance(1000)
  assert.deepEqual(calls, [1])
})
