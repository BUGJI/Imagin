#!/usr/bin/env node
/**
 * Synthetic semantic-index benchmark.
 *
 * The app performs coverage, job selection and recall over each root's
 * `cache.db`. This harness builds the same tables at 1k–500k scale and measures
 * the SQL-only parts that dominate indexing and search startup, so regressions
 * are visible without a GUI:
 *
 *   npm run bench:embedding -- --sizes 1000,10000,50000,100000
 *
 * The companion protocol for browsing/thumbnails/CPU/RSS and pause/cancel
 * checks lives in docs/embedding-performance.md.
 */
import { mkdirSync, mkdtempSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, dirname } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

const args = process.argv.slice(2)
function arg(name, fallback) {
  const index = args.indexOf('--' + name)
  return index >= 0 && args[index + 1] ? args[index + 1] : fallback
}

const sizes = arg('sizes', '1000,10000,50000,100000')
  .split(',')
  .map((value) => Number(value.trim()))
  .filter((value) => Number.isInteger(value) && value > 0)
const dim = Number(arg('dim', '512'))
const codec = arg('codec', 'f16')
const repeats = Math.max(1, Number(arg('repeats', '3')))
const out = arg('out', '')
const jsonOut = arg('json', '')

if (!sizes.length || !Number.isInteger(dim) || dim <= 0) {
  console.error('usage: bench:embedding -- --sizes 1000,10000 [--dim 512] [--codec f16|f32] [--repeats 3]')
  process.exit(2)
}

const COVERAGE_SQL = `
SELECT f.rel,
       CASE WHEN v.rel IS NOT NULL AND v.dim=?2
                 AND v.codec IN ('f16','f32')
                 AND length(v.vector)=v.dim*CASE v.codec WHEN 'f16' THEN 2 ELSE 4 END
            THEN 1 ELSE 0 END AS valid,
       a.state
FROM files f
LEFT JOIN embedding_vectors v ON v.image_key=?1 AND v.rel=f.rel
LEFT JOIN embedding_attempts a ON a.image_key=?1 AND a.rel=f.rel
ORDER BY f.rel`

const SELECT_SQL = `
SELECT f.rel, f.size, f.mtime_ns,
       CASE WHEN v.rel IS NOT NULL AND v.dim=?2
                 AND v.codec IN ('f16','f32')
                 AND length(v.vector)=v.dim*CASE v.codec WHEN 'f16' THEN 2 ELSE 4 END
            THEN 1 ELSE 0 END AS valid,
       a.state
FROM files f
LEFT JOIN embedding_vectors v ON v.image_key=?1 AND v.rel=f.rel
LEFT JOIN embedding_attempts a ON a.image_key=?1 AND a.rel=f.rel
ORDER BY f.rel`

const RECALL_SQL = `
SELECT v.rel, v.vector
FROM embedding_vectors v JOIN files f ON f.rel=v.rel
WHERE v.image_key=? AND v.dim=? AND v.codec=?
ORDER BY v.rel`

function vectorTemplate(dim, codec) {
  if (codec === 'f32') {
    const buffer = Buffer.alloc(dim * 4)
    for (let i = 0; i < dim; i++) buffer.writeFloatLE(i % 2 === 0 ? 0.6 : 0.8, i * 4)
    return buffer
  }
  // Little-endian f16 values 0x3C00 (1.0) and 0x3800 (0.5), a valid non-zero
  // vector without paying random-vector generation cost per row.
  const buffer = Buffer.alloc(dim * 2)
  for (let i = 0; i < dim; i++) buffer.writeUInt16LE(i % 2 === 0 ? 0x3c00 : 0x3800, i * 2)
  return buffer
}

function decodeF16(buffer) {
  const out = new Float32Array(buffer.length / 2)
  for (let i = 0; i < out.length; i++) {
    const value = buffer.readUInt16LE(i * 2)
    const sign = (value & 0x8000) === 0 ? 1 : -1
    const exponent = (value >> 10) & 0x1f
    const fraction = value & 0x3ff
    if (exponent === 0) out[i] = sign * 2 ** -14 * (fraction / 1024)
    else if (exponent === 0x1f) out[i] = fraction ? Number.NaN : sign * Infinity
    else out[i] = sign * 2 ** (exponent - 15) * (1 + fraction / 1024)
  }
  return out
}

function decodeF32(buffer) {
  const out = new Float32Array(buffer.length / 4)
  for (let i = 0; i < out.length; i++) out[i] = buffer.readFloatLE(i * 4)
  return out
}

function percentile(values, fraction) {
  const sorted = [...values].sort((a, b) => a - b)
  return sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * fraction))]
}

function timeIt(operation) {
  const start = performance.now()
  const value = operation()
  return { value, ms: performance.now() - start }
}

function prepare(db, count) {
  db.exec(`
    PRAGMA journal_mode=WAL;
    PRAGMA synchronous=OFF;
    CREATE TABLE files(rel TEXT PRIMARY KEY, size INTEGER NOT NULL, mtime_ns INTEGER NOT NULL);
    CREATE TABLE embedding_vectors(
      image_key TEXT NOT NULL,
      rel TEXT NOT NULL,
      dim INTEGER NOT NULL,
      codec TEXT NOT NULL,
      vector BLOB NOT NULL,
      created_at INTEGER NOT NULL,
      PRIMARY KEY (image_key, rel)
    );
    CREATE INDEX idx_embedding_vectors_rel ON embedding_vectors(rel);
    CREATE TABLE embedding_attempts(
      image_key TEXT NOT NULL,
      rel TEXT NOT NULL,
      state TEXT NOT NULL,
      error_code TEXT,
      error_kind TEXT,
      error_message TEXT,
      stage TEXT,
      updated_at INTEGER NOT NULL,
      PRIMARY KEY (image_key, rel)
    );
    CREATE INDEX idx_embedding_attempts_rel ON embedding_attempts(rel);
  `)
  const template = vectorTemplate(dim, codec)
  const insertFile = db.prepare('INSERT INTO files(rel, size, mtime_ns) VALUES (?, ?, ?)')
  const insertVector = db.prepare(
    'INSERT INTO embedding_vectors(image_key, rel, dim, codec, vector, created_at) VALUES (?, ?, ?, ?, ?, ?)',
  )
  const insertAttempt = db.prepare(
    "INSERT INTO embedding_attempts(image_key, rel, state, updated_at) VALUES (?, ?, 'ok', 0)",
  )
  const start = performance.now()
  db.exec('BEGIN')
  for (let i = 0; i < count; i++) {
    const rel = `pics/${String(i).padStart(8, '0')}.jpg`
    insertFile.run(rel, 10, 1)
    insertVector.run('local', rel, dim, codec, template, 0)
    insertAttempt.run('local', rel)
  }
  db.exec('COMMIT')
  db.exec('PRAGMA wal_checkpoint(TRUNCATE)')
  return performance.now() - start
}

const rows = []
for (const size of sizes) {
  const dir = mkdtempSync(join(tmpdir(), 'imagin-embed-bench-'))
  const file = join(dir, 'cache.db')
  const db = new DatabaseSync(file)
  const warnings = []
  try {
    const buildMs = prepare(db, size)
    const sizeBytes = statSync(file).size
    const coverage = db.prepare(COVERAGE_SQL)
    const select = db.prepare(SELECT_SQL)
    const recall = db.prepare(RECALL_SQL)
    const query = new Float32Array(dim).fill(1 / Math.sqrt(dim))

    const coverageMs = []
    const selectMs = []
    const recallMs = []
    const rss = []
    let usable = 0
    let selected = 0
    let top = 0
    for (let i = 0; i < repeats; i++) {
      rss.push(process.memoryUsage().rss)
      const coverageRun = timeIt(() => {
        let count = 0
        for (const row of coverage.iterate('local', dim)) count += row.valid
        return count
      })
      usable = coverageRun.value
      coverageMs.push(coverageRun.ms)
      const selectRun = timeIt(
        () => select.all('local', dim).filter((row) => !row.valid && row.state !== 'failed').length,
      )
      selected = selectRun.value
      selectMs.push(selectRun.ms)
      const recallRun = timeIt(() => {
        let best = 0
        for (const row of recall.iterate('local', dim, codec)) {
          const bytes = Buffer.from(row.vector)
          const values = codec === 'f16' ? decodeF16(bytes) : decodeF32(bytes)
          let score = 0
          for (let d = 0; d < values.length; d++) score += values[d] * query[d]
          if (score > best) best = score
        }
        return best
      })
      top = recallRun.value
      recallMs.push(recallRun.ms)
    }
    if (usable !== size) warnings.push(`usable ${usable} != ${size}`)
    if (selected !== 0) warnings.push(`selected ${selected} != 0`)
    if (!(top > 0)) warnings.push('recall produced no positive score')
    rows.push({
      size,
      dim,
      codec,
      buildMs: Math.round(buildMs),
      coverageMs: Number(percentile(coverageMs, 0.5).toFixed(2)),
      selectMs: Number(percentile(selectMs, 0.5).toFixed(2)),
      recallMs: Number(percentile(recallMs, 0.5).toFixed(2)),
      recallPerSecond: Math.round(size / (percentile(recallMs, 0.5) / 1000)),
      dbMb: Number((sizeBytes / 1024 / 1024).toFixed(1)),
      rssMb: Number((Math.max(...rss) / 1024 / 1024).toFixed(1)),
      warnings,
    })
  } finally {
    db.close()
    rmSync(dir, { recursive: true, force: true })
  }
}

const header = '| images | coverage (ms) | select pending (ms) | recall scan (ms) | vectors/s | cache.db (MB) | max RSS (MB) |'
const table = [
  header,
  '| ---: | ---: | ---: | ---: | ---: | ---: | ---: |',
  ...rows.map(
    (row) =>
      `| ${row.size} | ${row.coverageMs} | ${row.selectMs} | ${row.recallMs} | ${row.recallPerSecond} | ${row.dbMb} | ${row.rssMb} |`,
  ),
].join('\n')

const report = [
  `# Embedding index benchmark`,
  '',
  `- generated: ${new Date().toISOString()}`,
  `- node: ${process.version} (SQLite ${process.versions.sqlite})`,
  `- dim: ${dim}, codec: ${codec}, repeats: ${repeats} (median)`,
  '- coverage/select use the production structural validation SQL (no vector decode).',
  '- recall decodes every vector and scans top-1, representing a cold semantic search.',
  '',
  table,
  '',
]
for (const row of rows) {
  if (row.warnings.length) report.push(`- ${row.size}: ${row.warnings.join('; ')}`)
}
const text = report.join('\n')
console.log(text)
if (out) {
  mkdirSync(dirname(out), { recursive: true })
  writeFileSync(out, text + '\n')
  console.log(`wrote ${out}`)
}
if (jsonOut) {
  mkdirSync(dirname(jsonOut), { recursive: true })
  writeFileSync(jsonOut, JSON.stringify({ generatedAt: new Date().toISOString(), dim, codec, repeats, rows }, null, 2) + '\n')
  console.log(`wrote ${jsonOut}`)
}
