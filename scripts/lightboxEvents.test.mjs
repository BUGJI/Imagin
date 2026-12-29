import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { registerHooks, stripTypeScriptTypes } from 'node:module'
import { test } from 'node:test'
import { mockIPC } from '@tauri-apps/api/mocks'
import { createRenderer, h, markRaw, nextTick, ref } from 'vue'
import { compileScript, parse } from 'vue/compiler-sfc'
import './registerSource.mjs'

// 运行灯箱的真实模板和组件逻辑，省略独立工具栏与信息面板。
registerHooks({
  load(url, context, next) {
    if (!url.endsWith('.vue')) return next(url, context)
    let source = 'export default () => null'
    if (url.endsWith('/Lightbox.vue')) {
      const { descriptor } = parse(readFileSync(new URL(url), 'utf8'), { filename: 'Lightbox.vue' })
      const script = compileScript(descriptor, { id: 'lightbox', inlineTemplate: true })
      source = stripTypeScriptTypes(script.content)
    }
    return { format: 'module', source, shortCircuit: true }
  },
})

globalThis.window = { setTimeout, clearTimeout, addEventListener() {}, removeEventListener() {} }
mockIPC((cmd) => {
  assert.ok(['list_tags', 'get_image_tag_names'].includes(cmd))
  return []
})
const { default: Lightbox } = await import('../src/components/Lightbox.vue')
globalThis.HTMLElement = class {}
globalThis.Image = class {}
globalThis.document = { body: { classList: { add() {}, remove() {} } } }

function setup(t, hasThumb = true) {
  const index = ref(0)
  const items = ['a', 'b', 'c'].map((name) => ({
    rootId: 1, rel: name + '.jpg', name, ext: 'jpg', mtime: 1, mtimeRemNs: 0, size: 100,
    hasThumb, thumbVersion: hasThumb ? 1 : 0,
  }))

  // 保留被替换节点上的事件，模拟快速翻页后异步返回的 load / error。
  const nodes = new Set()
  const renderer = createRenderer({
    createElement: () => markRaw({ focus() {} }),
    createComment: () => ({}),
    createText: () => ({}),
    setText() {},
    setElementText() {},
    querySelector: () => document.body,
    parentNode: (el) => el.parent,
    nextSibling: () => null,
    insert(el, parent) {
      el.parent = parent
      nodes.add(el)
    },
    remove(el) { nodes.delete(el) },
    patchProp(el, key, prev, value) { el[key] = value },
  })
  const app = renderer.createApp({
    render: () => h(Lightbox, {
      rootId: 1, items, index: index.value, 'onUpdate:index': (i) => { index.value = i },
    }),
  })
  app.component('el-tooltip', () => null)
  app.mount({})
  t.after(() => app.unmount())
  const find = (name) => [...nodes].find((el) => el.class?.split(' ').includes(name))
  return { index, find, image: () => find('lb-img') }
}

test('上一张的错误不会让当前图误降级，当前图仍可正常回退', async (t) => {
  const { index, image, find } = setup(t)
  const old = image()
  index.value = 1
  await nextTick()
  old.onError({ target: old })
  await nextTick()
  assert.match(image().src, /\/orig\/b\.jpg/)
  image().onError({ target: image() })
  await nextTick()
  assert.match(image().src, /\/thumb\/b\.jpg/)
  image().onLoad({ target: image() })
  await nextTick()
  assert.ok(find('lb-notice'))
})

test('无缩略图时，迟到错误不会把当前图标记为失败并跳过', async (t) => {
  const { index, image, find } = setup(t, false)
  const old = image()
  index.value = 1
  await nextTick()
  old.onError({ target: old })
  await nextTick()
  assert.ok(!find('lb-failed'))
  find('lb-prev').onClick()
  await nextTick()
  find('lb-next').onClick()
  await nextTick()
  assert.equal(index.value, 1)
})

test('即使翻回同一 URL，旧节点的 load 也不能提前结束新图加载', async (t) => {
  const { index, image } = setup(t)
  const old = image()
  index.value = 1
  await nextTick()
  index.value = 0
  await nextTick()
  assert.notEqual(old, image())
  assert.equal(old.src, image().src)
  old.onLoad({ target: old })
  await nextTick()
  assert.match(image().class, /is-loading/)
  image().onLoad({ target: image() })
  await nextTick()
  assert.doesNotMatch(image().class, /is-loading/)
})
