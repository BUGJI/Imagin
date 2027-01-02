#!/usr/bin/env node
// Downloads the semantic-search acceptance dataset from Wikimedia Commons and
// verifies every file against the sha256 recorded in manifest.json.
//
// Usage:
//   node tests/semantic-eval/download.mjs [--force]
//
// The images are not committed to the repository. The manifest records the
// source page, author, license and license URL for every image.
import { Buffer } from 'node:buffer'
import { createHash } from 'node:crypto'
import { mkdir, readFile, writeFile } from 'node:fs/promises'
import path from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

const root = path.dirname(fileURLToPath(import.meta.url))
const force = process.argv.includes('--force')
const manifest = JSON.parse(await readFile(path.join(root, 'manifest.json'), 'utf8'))

async function sha256(buffer) {
  return createHash('sha256').update(buffer).digest('hex')
}

let downloaded = 0
let skipped = 0
for (const image of manifest.images) {
  const target = path.join(root, image.file)
  await mkdir(path.dirname(target), { recursive: true })
  let bytes
  try {
    bytes = await readFile(target)
    if (force || (await sha256(bytes)) !== image.sha256) bytes = undefined
  } catch {
    bytes = undefined
  }
  if (!bytes) {
    const response = await fetch(image.downloadUrl, {
      headers: { 'User-Agent': 'Imagin-semantic-eval/1.0 (dataset download)' },
    })
    if (!response.ok) {
      throw new Error(`download failed for ${image.id}: HTTP ${response.status}`)
    }
    bytes = Buffer.from(await response.arrayBuffer())
    downloaded++
    await writeFile(target, bytes)
  } else {
    skipped++
  }
  const digest = await sha256(bytes)
  if (digest !== image.sha256) {
    throw new Error(
      `sha256 mismatch for ${image.id}: expected ${image.sha256}, got ${digest}`,
    )
  }
}
console.log(
  `dataset ready: ${manifest.images.length} images (${downloaded} downloaded, ${skipped} verified from cache)`,
)
