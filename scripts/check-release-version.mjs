import { readFileSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const TAG_PATTERN = /^v(\d+\.\d+\.\d+)$/

export function parseReleaseTag(tag) {
  const match = TAG_PATTERN.exec(tag)
  if (!match) {
    throw new Error(`发布标签必须为 vX.Y.Z 格式，实际为：${tag}`)
  }
  return match[1]
}

export function extractCargoTomlVersion(toml) {
  const match = /^\[package\][\s\S]*?^version\s*=\s*"([^"]+)"/m.exec(toml)
  if (!match) {
    throw new Error('无法从 Cargo.toml 读取 [package] version')
  }
  return match[1]
}

export function extractCargoLockVersion(lock) {
  const match = /\[\[package\]\]\r?\nname = "imagin"\r?\nversion = "([^"]+)"/.exec(lock)
  if (!match) {
    throw new Error('无法从 Cargo.lock 读取 imagin 的 version')
  }
  return match[1]
}

export function collectReleaseVersions(root = REPO_ROOT) {
  const read = (relative) => readFileSync(path.join(root, relative), 'utf8')
  const pkg = JSON.parse(read('package.json'))
  const packageLock = JSON.parse(read('package-lock.json'))
  const tauriConfig = JSON.parse(read('src-tauri/tauri.conf.json'))

  return {
    'package.json': pkg.version,
    'package-lock.json': packageLock.version,
    'package-lock.json#packages[""]': packageLock.packages?.['']?.version,
    'src-tauri/tauri.conf.json': tauriConfig.version,
    'src-tauri/Cargo.toml': extractCargoTomlVersion(read('src-tauri/Cargo.toml')),
    'src-tauri/Cargo.lock': extractCargoLockVersion(read('src-tauri/Cargo.lock')),
  }
}

export function checkReleaseVersion(tag, root = REPO_ROOT) {
  const expected = parseReleaseTag(tag)
  const versions = collectReleaseVersions(root)
  const mismatches = Object.entries(versions).filter(([, version]) => version !== expected)
  if (mismatches.length > 0) {
    const details = mismatches
      .map(([source, version]) => `  - ${source}: ${version ?? '(缺失)'}，期望 ${expected}`)
      .join('\n')
    throw new Error(`发布标签 ${tag} 与以下版本号不一致：\n${details}`)
  }
  return { tag, version: expected, versions }
}

function main() {
  const tag = process.argv[2] ?? process.env.GITHUB_REF_NAME
  if (!tag) {
    console.error('用法：node scripts/check-release-version.mjs vX.Y.Z')
    process.exit(1)
  }
  try {
    const { version, versions } = checkReleaseVersion(tag)
    console.log(`发布版本校验通过：${tag}`)
    for (const [source, value] of Object.entries(versions)) {
      console.log(`  ${source}: ${value}`)
    }
    console.log(`版本号：${version}`)
  } catch (error) {
    console.error(`::error::${error.message}`)
    process.exit(1)
  }
}

const isMain = process.argv[1]
  && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href

if (isMain) {
  main()
}
