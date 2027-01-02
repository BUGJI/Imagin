import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { DatabaseSync } from 'node:sqlite'
import test from 'node:test'

// Exercise the SQL in the design itself. No application database, images or network.
const design = readFileSync(new URL('../docs/embedding-design.md', import.meta.url), 'utf8')
  .replaceAll('\r\n', '\n')

function sql(name) {
  const marker = '```sql\n-- embedding-' + name + '\n'
  const sections = design.split(marker)
  assert.equal(sections.length, 2, 'expected exactly one ' + name + ' block')
  return sections[1].split('\n```')[0]
}

function database(t) {
  const db = new DatabaseSync(':memory:')
  t.after(() => db.close())
  return db
}

function cache(t) {
  const db = database(t)
  db.exec(`
    CREATE TABLE files(rel TEXT PRIMARY KEY, size INTEGER DEFAULT 10, mtime_ns INTEGER DEFAULT 1);
    INSERT INTO files(rel) VALUES ('a'), ('b'), ('c');
  `)
  db.exec(sql('cache'))
  return db
}

function coverage(db, key = 'local') {
  return db.prepare(sql('coverage')).all({ key, dim: 2 })
    .map(row => [row.rel, row.status, row.refresh_failed]).sort()
}

function record(db, rel, state, mtime = 1) {
  return db.prepare(sql('attempt')).run({
    key: 'local', rel, state, mtime, size: 10, now: 100,
    error: state === 'failed' ? 'unsupportedImage' : null,
    error_kind: state === 'failed' ? 'imageDecode' : null,
    error_message: state === 'failed' ? 'unsupported image' : null,
    stage: state === 'failed' ? 'decode' : 'store',
  }).changes
}

// Unit axes in little-endian f32 for two independent concepts.
function vector(db, rel, x, y, key = 'local') {
  const bytes = Buffer.alloc(8)
  bytes.writeFloatLE(x, 0)
  bytes.writeFloatLE(y, 4)
  db.prepare("INSERT INTO embedding_vectors VALUES (?, ?, 2, 'f32', ?, 0)").run(key, rel, bytes)
}

test('remote grants distinguish text, image roots and capped reranking', t => {
  const db = database(t)
  db.exec(sql('profiles'))
  const grant = db.prepare(`
    INSERT INTO embedding_grants (profile_id, revision, origin, purpose, root_scope, max_items)
    VALUES ('p', 1, 'https://example.com', ?, ?, ?)
  `)
  grant.run('query', '', null)
  grant.run('build', 'a', null)
  grant.run('auto-add', 'a', null)
  grant.run('rerank', 'a', 5)
  grant.run('rerank', 'b', 10)
  assert.throws(() => grant.run('query', 'a', null), /CHECK/)
  assert.throws(() => grant.run('build', '', null), /CHECK/)
  assert.throws(() => grant.run('rerank', 'c', null), /CHECK/)
  assert.throws(() => grant.run('rerank', 'c', 51), /CHECK/)
  assert.throws(() => grant.run('rerank', 'c', 1.5), /CHECK/)

  const lookup = db.prepare(sql('grant'))
  const target = { profile: 'p', revision: 1, origin: 'https://example.com', purpose: 'rerank', scope: 'a' }
  assert.equal(lookup.get(target).max_items, 5)
  assert.equal(lookup.get({ ...target, scope: 'b' }).max_items, 10)
  for (const change of [{ revision: 2 }, { scope: 'c' }, { origin: 'https://other.example' },
    { profile: 'other' }, { scope: 'b', purpose: 'auto-add' }]) {
    assert.equal(lookup.get({ ...target, ...change }), undefined)
  }
  db.exec("DELETE FROM embedding_grants WHERE purpose='rerank'")
  assert.equal(lookup.get(target), undefined)
})

test('updates and deletions invalidate all spaces by path, unrelated rows survive', t => {
  const db = cache(t)
  db.exec(sql('cache')) // repeat the migration
  for (const key of ['local', 'old']) {
    for (const rel of ['a', 'b', 'c']) {
      vector(db, rel, 1, 0, key)
      db.prepare("INSERT INTO embedding_attempts(image_key, rel, state, updated_at) VALUES (?, ?, 'ok', 0)").run(key, rel)
    }
  }
  db.exec(`
    UPDATE files SET size=size;
    UPDATE files SET mtime_ns=2 WHERE rel='a';
    DELETE FROM files WHERE rel='b';
  `)
  for (const table of ['embedding_vectors', 'embedding_attempts']) {
    const rows = db.prepare('SELECT image_key,rel FROM ' + table + ' ORDER BY image_key').all()
    assert.deepEqual(rows.map(row => [row.image_key, row.rel]), [['local', 'c'], ['old', 'c']])
  }
  db.exec("UPDATE files SET size=11 WHERE rel='c'")
  assert.deepEqual(coverage(db), [['a', 'pending', 0], ['c', 'pending', 0]])
  // A new database must not depend on ANALYZE to find an index starting with rel.
  for (const table of ['embedding_vectors', 'embedding_attempts']) {
    const indexes = db.prepare(`
      SELECT 1 FROM pragma_index_list(?) AS i JOIN pragma_index_info(i.name) AS c
      WHERE c.seqno=0 AND c.name='rel' AND i.partial=0
    `).get(table)
    assert.ok(indexes, table)
  }
})

test('a failed refresh stays usable and does not count as a second picture', t => {
  const db = cache(t)
  assert.equal(record(db, 'a', 'ok'), 1)
  vector(db, 'a', 1, 0)
  record(db, 'a', 'failed')
  record(db, 'b', 'failed')
  assert.deepEqual(coverage(db), [['a', 'usable', 1], ['b', 'failed', 0], ['c', 'pending', 0]])
  record(db, 'a', 'ok')
  assert.deepEqual(coverage(db)[0], ['a', 'usable', 0])
  assert.ok(coverage(db, 'other').every(([, state]) => state === 'pending'))
})

test('late success and failure cannot claim a changed or deleted file', t => {
  const db = cache(t)
  db.exec("UPDATE files SET mtime_ns=2 WHERE rel='a'; DELETE FROM files WHERE rel='b'")
  for (const state of ['ok', 'failed']) {
    assert.equal(record(db, 'a', state), 0)
    assert.equal(record(db, 'b', state), 0)
  }
  assert.equal(record(db, 'a', 'failed', 2), 1)
  assert.deepEqual(coverage(db), [['a', 'failed', 0], ['c', 'pending', 0]])
})

test('reference ranking isolates the active space and distinguishes zero from no threshold', t => {
  const db = cache(t)
  vector(db, 'a', 1, 0)
  vector(db, 'b', 0, 1)
  vector(db, 'c', -1, 0)
  vector(db, 'c', 1, 0, 'old')
  vector(db, 'removed', 1, 0)
  const read = db.prepare(sql('recall'))
  assert.equal(read.all({ key: 'local', dim: 3 }).length, 0)
  const rows = read.all({ key: 'local', dim: 2 })
  assert.deepEqual(rows.map(row => row.rel), ['a', 'b', 'c'])
  function rank(x, y, min = null) {
    return rows.map(({ rel, vector }) => {
      const buf = Buffer.from(vector)
      return { rel, score: x * buf.readFloatLE(0) + y * buf.readFloatLE(4) }
    }).filter(hit => min === null || hit.score >= min)
      .sort((a, b) => b.score - a.score).map(hit => hit.rel)
  }
  assert.deepEqual(rank(1, 0), ['a', 'b', 'c'])
  assert.deepEqual(rank(1, 0, 0), ['a', 'b'])
  assert.deepEqual(rank(0, 1), ['b', 'a', 'c'])
  assert.throws(() => db.exec(`
    INSERT INTO embedding_vectors VALUES ('old','a',2,'f16',X'003C',0)
  `), /CHECK/)
})

if (process.env.IMAGIN_EMBED_BENCH === '1') {
  test('100k synthetic rows: invalidate 100 pictures per transaction', t => {
    const db = cache(t)
    db.exec(`
      DELETE FROM files;
      WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<99999)
      INSERT INTO files(rel) SELECT printf('pics/%06d.jpg', i) FROM n;
      INSERT INTO embedding_vectors SELECT 'local', rel, 2, 'f16', X'003C0000', 0 FROM files;
      INSERT INTO embedding_attempts(image_key, rel, state, updated_at) SELECT 'local', rel, 'ok', 0 FROM files;
    `)
    const update = db.prepare('UPDATE files SET mtime_ns=2 WHERE rel=?')
    const paths = Array.from({ length: 100 }, (_, i) => 'pics/' + String(i * 997).padStart(6, '0') + '.jpg')
    const times = []
    for (let i = 0; i < 6; i++) {
      db.exec('BEGIN')
      const start = performance.now()
      for (const rel of paths) update.run(rel)
      if (i > 0) times.push(performance.now() - start)
      for (const table of ['embedding_vectors', 'embedding_attempts']) {
        assert.equal(db.prepare('SELECT count(*) AS n FROM ' + table).get().n, 99900)
      }
      db.exec('ROLLBACK')
    }
    t.diagnostic('Median update time, SQLite ' + process.versions.sqlite + ': ' +
      times.sort((a, b) => a - b)[2].toFixed(3) + ' ms')
  })
}
