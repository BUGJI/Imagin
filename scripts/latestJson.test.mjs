import assert from 'node:assert/strict'
import { test } from 'node:test'

import { buildLatestJson, REQUIRED_PLATFORMS, selectUpdaterAssets } from './generate-latest-json.mjs'

const baseSigs = [
  'Imagin_1.2.3_x64-setup.exe.sig',
  'Imagin_1.2.3_amd64.AppImage.sig',
  'Imagin_1.2.3_aarch64.app.tar.gz.sig',
  'Imagin_1.2.3_x64.app.tar.gz.sig',
]

test('选择四个平台的更新包签名，Windows 优先 NSIS', () => {
  const selected = selectUpdaterAssets([
    ...baseSigs,
    'Imagin_1.2.3_x64_en-US.msi.sig',
  ])
  assert.deepEqual(selected, {
    'windows-x86_64': 'Imagin_1.2.3_x64-setup.exe.sig',
    'linux-x86_64': 'Imagin_1.2.3_amd64.AppImage.sig',
    'darwin-aarch64': 'Imagin_1.2.3_aarch64.app.tar.gz.sig',
    'darwin-x86_64': 'Imagin_1.2.3_x64.app.tar.gz.sig',
  })
})

test('Windows 只有 MSI 签名时回退到 MSI', () => {
  const selected = selectUpdaterAssets([
    'Imagin_1.2.3_x64_en-US.msi.sig',
    'Imagin_1.2.3_amd64.AppImage.sig',
    'Imagin_1.2.3_aarch64.app.tar.gz.sig',
    'Imagin_1.2.3_x86_64.app.tar.gz.sig',
  ])
  assert.equal(selected['windows-x86_64'], 'Imagin_1.2.3_x64_en-US.msi.sig')
  assert.equal(selected['darwin-x86_64'], 'Imagin_1.2.3_x86_64.app.tar.gz.sig')
})

test('生成包含全部平台 URL 与签名的 latest.json', () => {
  const manifest = buildLatestJson({
    tag: 'v1.2.3',
    repo: 'BUGJI/Imagin',
    sigFiles: baseSigs.map((name) => ({ name, content: `sig:${name}\n` })),
    notes: '更新说明',
    pubDate: '2026-12-28T00:00:00.000Z',
  })
  assert.equal(manifest.version, '1.2.3')
  assert.equal(manifest.notes, '更新说明')
  assert.equal(manifest.pub_date, '2026-12-28T00:00:00.000Z')
  assert.deepEqual(Object.keys(manifest.platforms).sort(), [...REQUIRED_PLATFORMS].sort())
  assert.deepEqual(manifest.platforms['windows-x86_64'], {
    signature: 'sig:Imagin_1.2.3_x64-setup.exe.sig',
    url: 'https://github.com/BUGJI/Imagin/releases/download/v1.2.3/Imagin_1.2.3_x64-setup.exe',
  })
  assert.equal(
    manifest.platforms['darwin-aarch64'].url,
    'https://github.com/BUGJI/Imagin/releases/download/v1.2.3/Imagin_1.2.3_aarch64.app.tar.gz',
  )
})

test('缺少任一平台签名时拒绝生成不完整清单', () => {
  const sigFiles = baseSigs
    .filter((name) => !name.includes('aarch64'))
    .map((name) => ({ name, content: 'sig' }))
  assert.throws(
    () => buildLatestJson({ tag: 'v1.2.3', repo: 'BUGJI/Imagin', sigFiles }),
    /darwin-aarch64/,
  )
})
