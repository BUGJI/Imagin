import assert from 'node:assert/strict'
import { test } from 'node:test'

import { imageUrl, setProtocolBase } from '../src/utils/url.ts'

test('setProtocolBase 去除尾部斜杠，imageUrl 按路径段编码相对路径', () => {
  setProtocolBase('imagin://localhost///')
  assert.equal(
    imageUrl(3, '子目录/山 1 #%&.png', 'thumb', 7),
    'imagin://localhost/3/thumb/%E5%AD%90%E7%9B%AE%E5%BD%95/%E5%B1%B1%201%20%23%25%26.png?v=7',
  )
  assert.equal(
    imageUrl(12, 'a/b.png', 'orig', '1000-123'),
    'imagin://localhost/12/orig/a/b.png?v=1000-123',
  )
})

test('imageUrl 保留 Windows/Android 自定义协议基址和根级路径', () => {
  setProtocolBase('http://imagin.localhost/')
  assert.equal(imageUrl(1, 'cover.png', 'orig', 1), 'http://imagin.localhost/1/orig/cover.png?v=1')
})
