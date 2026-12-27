import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import test from 'node:test'
import { fileURLToPath } from 'node:url'
import { createApp } from 'vue'
import ElementPlus from '../src/elementPlus.ts'

test('按需注册的 Element Plus 组件覆盖全部模板，包括异步设置页', () => {
  const app = createApp({})
  app.use(ElementPlus)
  const src = fileURLToPath(new URL('../src/', import.meta.url))
  for (const file of readdirSync(src, { recursive: true })) {
    if (!file.endsWith('.vue')) continue
    const code = readFileSync(join(src, file), 'utf8')
    for (const [, tag] of code.matchAll(/<(el-[a-z0-9-]+)\b/g)) {
      const name = tag.replace(/(^|-)([a-z])/g, (_, prefix, letter) => letter.toUpperCase())
      assert.ok(app.component(name), file + ' 未注册组件 ' + name)
    }
  }
})
