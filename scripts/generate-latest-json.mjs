import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { pathToFileURL } from 'node:url'

export const REQUIRED_PLATFORMS = [
  'windows-x86_64',
  'linux-x86_64',
  'darwin-aarch64',
  'darwin-x86_64',
]

function pickFirst(files, predicate) {
  return [...files].filter(predicate).sort()[0]
}

export function selectUpdaterAssets(files) {
  const appArchive = (file) => file.endsWith('.app.tar.gz.sig')
  return {
    'windows-x86_64': pickFirst(files, (file) => file.endsWith('-setup.exe.sig'))
      ?? pickFirst(files, (file) => file.endsWith('.msi.sig')),
    'linux-x86_64': pickFirst(files, (file) => file.endsWith('.AppImage.sig')),
    'darwin-aarch64': pickFirst(
      files,
      (file) => appArchive(file) && /(?:^|[_-])(aarch64|arm64)(?:[_.-]|$)/.test(file),
    ),
    'darwin-x86_64': pickFirst(
      files,
      (file) => appArchive(file) && /(?:^|[_-])(x86_64|x64|amd64)(?:[_.-]|$)/.test(file),
    ),
  }
}

export function buildLatestJson({ tag, repo, sigFiles, notes, pubDate }) {
  const version = tag.replace(/^v/, '')
  const selected = selectUpdaterAssets(sigFiles.map((file) => file.name))
  const platforms = {}
  const missing = []

  for (const platform of REQUIRED_PLATFORMS) {
    const sigName = selected[platform]
    if (!sigName) {
      missing.push(platform)
      continue
    }
    const sigFile = sigFiles.find((file) => file.name === sigName)
    const signature = sigFile?.content.trim()
    if (!signature) {
      throw new Error(`签名文件为空：${sigName}`)
    }
    const bundleName = sigName.slice(0, -'.sig'.length)
    platforms[platform] = {
      signature,
      url: `https://github.com/${repo}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(bundleName)}`,
    }
  }

  if (missing.length > 0) {
    throw new Error(
      `缺少以下平台的更新包签名：${missing.join(', ')}。` +
        '请确认签名密钥已配置且四个平台的构建都成功生成了 .sig 文件。',
    )
  }

  return {
    version,
    notes: notes ?? `Imagin ${tag} 发布说明：https://github.com/${repo}/releases/tag/${tag}`,
    pub_date: pubDate ?? new Date().toISOString(),
    platforms,
  }
}

export function readSigFiles(dir) {
  return readdirSync(dir)
    .filter((name) => name.endsWith('.sig'))
    .sort()
    .map((name) => ({
      name,
      content: readFileSync(path.join(dir, name), 'utf8'),
    }))
}

function parseArgs(argv) {
  const args = {}
  for (let i = 0; i < argv.length; i += 1) {
    const key = argv[i]
    if (!key.startsWith('--')) continue
    const value = argv[i + 1]
    if (value === undefined || value.startsWith('--')) {
      throw new Error(`参数 ${key} 缺少值`)
    }
    args[key.slice(2)] = value
    i += 1
  }
  return args
}

function main() {
  const args = parseArgs(process.argv.slice(2))
  const signDir = args['sig-dir']
  const tag = args.tag ?? process.env.GITHUB_REF_NAME
  const repo = args.repo ?? process.env.GITHUB_REPOSITORY
  if (!signDir || !tag || !repo || !args.output) {
    console.error(
      '用法：node scripts/generate-latest-json.mjs --tag vX.Y.Z --repo owner/repo --sig-dir <dir> --output latest.json [--notes <text>] [--pub-date <iso>]',
    )
    process.exit(1)
  }

  try {
    const manifest = buildLatestJson({
      tag,
      repo,
      sigFiles: readSigFiles(signDir),
      notes: args.notes,
      pubDate: args['pub-date'],
    })
    writeFileSync(args.output, `${JSON.stringify(manifest, null, 2)}\n`, 'utf8')
    console.log(`已生成 ${args.output} (${tag})：${Object.keys(manifest.platforms).join(', ')}`)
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
