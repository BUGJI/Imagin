import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  MAX_UPDATE_CHECK_TIMER_MS,
  UPDATE_CHECK_INTERVAL_OPTIONS,
  UPDATE_MODE_OPTIONS,
  autoUpdateCheckDelay,
  isAutoUpdateCheckDue,
  updateCheckIntervalMs,
  updateTimerChunkMs,
} from '../src/utils/updatePolicy.ts'

const HOUR = 60 * 60 * 1000
const DAY = 24 * HOUR

test('检测时机覆盖仅启动时、小时级、每天、每周与每月', () => {
  assert.deepEqual(
    UPDATE_CHECK_INTERVAL_OPTIONS.map((option) => option.value),
    ['startup', 'hourly', 'every3h', 'every6h', 'every12h', 'daily', 'weekly', 'monthly'],
  )
  assert.equal(updateCheckIntervalMs('startup'), null)
  assert.equal(updateCheckIntervalMs('hourly'), HOUR)
  assert.equal(updateCheckIntervalMs('every3h'), 3 * HOUR)
  assert.equal(updateCheckIntervalMs('every6h'), 6 * HOUR)
  assert.equal(updateCheckIntervalMs('every12h'), 12 * HOUR)
  assert.equal(updateCheckIntervalMs('daily'), DAY)
  assert.equal(updateCheckIntervalMs('weekly'), 7 * DAY)
  assert.equal(updateCheckIntervalMs('monthly'), 30 * DAY)
})

test('更新方式包含跳转发布页与应用内更新', () => {
  assert.deepEqual(
    UPDATE_MODE_OPTIONS.map((option) => option.value),
    ['release', 'inApp'],
  )
})

test('仅启动时始终视为到期且没有周期等待', () => {
  const now = 10 * DAY
  assert.equal(isAutoUpdateCheckDue(now - 1000, now, 'startup'), true)
  assert.equal(autoUpdateCheckDelay(now - 1000, now, 'startup'), null)
})

test('定时周期按上次成功检查时间判断是否到期', () => {
  const now = 100 * DAY
  assert.equal(isAutoUpdateCheckDue(0, now, 'daily'), true)
  assert.equal(isAutoUpdateCheckDue(now + 1, now, 'daily'), true)
  assert.equal(isAutoUpdateCheckDue(now - 2 * HOUR, now, 'hourly'), true)
  assert.equal(isAutoUpdateCheckDue(now - 30 * 60 * 1000, now, 'hourly'), false)
  assert.equal(isAutoUpdateCheckDue(now - 6 * DAY, now, 'weekly'), false)
  assert.equal(isAutoUpdateCheckDue(now - 7 * DAY, now, 'weekly'), true)
  assert.equal(isAutoUpdateCheckDue(now - 29 * DAY, now, 'monthly'), false)
  assert.equal(isAutoUpdateCheckDue(now - 30 * DAY, now, 'monthly'), true)
})

test('等待时间在到期时为 0，未到期时返回剩余毫秒数', () => {
  const now = 100 * DAY
  assert.equal(autoUpdateCheckDelay(0, now, 'daily'), 0)
  assert.equal(autoUpdateCheckDelay(now - 5 * HOUR, now, 'every6h'), HOUR)
  assert.equal(autoUpdateCheckDelay(now - 2 * DAY, now, 'weekly'), 5 * DAY)
  assert.equal(autoUpdateCheckDelay(now - 29 * DAY, now, 'monthly'), DAY)
})

test('长周期定时器按上限分段，避免超过 setTimeout 的 32 位范围', () => {
  assert.equal(updateTimerChunkMs(0), 0)
  assert.equal(updateTimerChunkMs(-1), 0)
  assert.equal(updateTimerChunkMs(Number.NaN), 0)
  assert.equal(updateTimerChunkMs(HOUR), HOUR)
  assert.equal(updateTimerChunkMs(30 * DAY), MAX_UPDATE_CHECK_TIMER_MS)
  assert.ok(MAX_UPDATE_CHECK_TIMER_MS < 2 ** 31 - 1)
})
