import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { afterEach, test } from 'node:test'

import {
  checkReleaseVersion,
  extractCargoLockVersion,
  extractCargoTomlVersion,
  parseReleaseTag,
} from './check-release-version.mjs'

const tempDirs = []

function makeReleaseFixture({ version = '1.2.3', overrides = {} } = {}) {
  const root = mkdtempSync(path.join(os.tmpdir(), 'imagin-release-version-'))
  tempDirs.push(root)
  mkdirSync(path.join(root, 'src-tauri'), { recursive: true })

  const files = {
    'package.json': JSON.stringify({ name: 'imagin', version }, null, 2),
    'package-lock.json': JSON.stringify({
      name: 'imagin',
      version,
      lockfileVersion: 3,
      packages: { '': { name: 'imagin', version } },
    }),
    'src-tauri/tauri.conf.json': JSON.stringify({ version }, null, 2),
    'src-tauri/Cargo.toml': `[package]\nname = "imagin"\nversion = "${version}"\n`,
    'src-tauri/Cargo.lock': `version = 4\n\n[[package]]\nname = "imagin"\nversion = "${version}"\n`,
  }
  Object.assign(files, overrides)
  for (const [relative, content] of Object.entries(files)) {
    writeFileSync(path.join(root, relative), content)
  }
  return root
}

afterEach(() => {
  while (tempDirs.length > 0) {
    rmSync(tempDirs.pop(), { recursive: true, force: true })
  }
})

test('解析严格的三段式发布标签', () => {
  assert.equal(parseReleaseTag('v1.2.3'), '1.2.3')
  for (const tag of ['1.2.3', 'v1.2', 'v1.2.3-beta', 'vfoo']) {
    assert.throws(() => parseReleaseTag(tag), /vX\.Y\.Z/)
  }
})

test('从 Cargo.toml 与 Cargo.lock 提取版本号', () => {
  assert.equal(extractCargoTomlVersion('[package]\nname = "x"\nversion = "2.0.1"\n'), '2.0.1')
  assert.equal(
    extractCargoLockVersion('[[package]]\nname = "other"\nversion = "9.9.9"\n\n[[package]]\nname = "imagin"\nversion = "2.0.1"\n'),
    '2.0.1',
  )
})

test('所有版本一致时校验通过', () => {
  const root = makeReleaseFixture({ version: '1.2.3' })
  const result = checkReleaseVersion('v1.2.3', root)
  assert.equal(result.version, '1.2.3')
  assert.equal(result.versions['package.json'], '1.2.3')
  assert.equal(result.versions['src-tauri/Cargo.lock'], '1.2.3')
})

test('任一版本不一致时报错并列出差异', () => {
  const root = makeReleaseFixture({
    version: '1.2.3',
    overrides: {
      'src-tauri/tauri.conf.json': JSON.stringify({ version: '1.2.2' }),
    },
  })
  assert.throws(
    () => checkReleaseVersion('v1.2.3', root),
    (error) => error.message.includes('src-tauri/tauri.conf.json') && error.message.includes('1.2.2'),
  )
})
