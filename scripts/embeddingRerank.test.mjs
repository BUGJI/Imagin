import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'
import { extname } from 'node:path'
import test from 'node:test'
import { mockIPC } from '@tauri-apps/api/mocks'

const source = new URL('../src/', import.meta.url).href
registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.startsWith(source) && specifier.startsWith('.') && !extname(specifier)) {
      return next(specifier.endsWith('/i18n') ? specifier + '/index.ts' : specifier + '.ts', context)
    }
    return next(specifier, context)
  },
})

globalThis.window = { setTimeout, clearTimeout }
Object.defineProperty(globalThis, 'localStorage', {
  configurable: true,
  value: { getItem: () => null, setItem() {} },
})

const { library, imageItems, searchText, applySearch, setSearchMode, rerankCurrent } = await import(
  '../src/stores/library.ts'
)

const flush = async () => {
  for (let i = 0; i < 12; i++) await new Promise((resolve) => setImmediate(resolve))
}

const coverage = { total: 3, usable: 3, pending: 0, failed: 0, refreshFailed: 0 }
const result = (searchId, rels) => ({
  items: rels.map((rel, index) => ({ rootId: 1, rel, name: rel, score: 0.9 - index * 0.1 })),
  imageKey: 'space-a',
  searchId,
  profileName: 'Preset',
  coverage,
  skippedRoots: [],
})

function resetLibrary() {
  library.roots = [{ id: 1, available: true }]
  library.activeRootId = 1
  library.view = 'folder'
  library.folder = ''
  library.query = ''
  library.searchMode = 'keyword'
  library.semanticCoverage = null
  library.semanticError = null
  library.semanticQueried = false
  library.semanticSearchId = null
  library.semanticReranked = false
  library.semanticRerankedCount = 0
  library.semanticRerankProfileName = ''
  library.semanticRerankLoading = false
  library.semanticRerankError = null
  library.total = 0
  searchText.value = ''
}

test('rerank replaces items and keeps recall order on failure', async (t) => {
  let failRerank = false
  const rerankCalls = []
  mockIPC((cmd, args) => {
    if (cmd === 'search_semantic') return result('s1', ['a.jpg', 'b.jpg'])
    if (cmd === 'rerank_semantic') {
      rerankCalls.push(args.searchId)
      if (failRerank) throw { code: 'embeddingTimeout' }
      return {
        searchId: 's1',
        items: [
          { rootId: 1, rel: 'b.jpg', name: 'b.jpg', score: 0.8 },
          { rootId: 1, rel: 'a.jpg', name: 'a.jpg', score: 0.2 },
        ],
        rerankedCount: 2,
        rerankProfileName: 'Rerank',
        imageKey: 'space-a',
      }
    }
    if (cmd === 'list_favorite_rels' || cmd === 'clear_semantic_search') return []
    assert.fail('unexpected command ' + cmd)
  })
  t.after(() => {
    resetLibrary()
  })

  resetLibrary()
  setSearchMode('semantic')
  searchText.value = 'night street'
  applySearch()
  await flush()
  assert.equal(library.semanticSearchId, 's1')
  assert.deepEqual(imageItems.value.map((item) => item.rel), ['a.jpg', 'b.jpg'])

  await rerankCurrent()
  assert.deepEqual(rerankCalls, ['s1'])
  assert.deepEqual(imageItems.value.map((item) => [item.rel, item.score]), [
    ['b.jpg', 0.8],
    ['a.jpg', 0.2],
  ])
  assert.equal(library.semanticReranked, true)
  assert.equal(library.semanticRerankedCount, 2)
  assert.equal(library.semanticRerankProfileName, 'Rerank')
  assert.equal(library.semanticRerankError, null)

  // Failure keeps the un-reranked recall order and exposes a non-blocking error.
  failRerank = true
  searchText.value = 'sunset'
  applySearch()
  await flush()
  await rerankCurrent()
  assert.equal(library.semanticReranked, false)
  assert.equal(library.semanticRerankError?.code, 'embeddingTimeout')
  assert.deepEqual(imageItems.value.map((item) => item.rel), ['a.jpg', 'b.jpg'])
})

test('late rerank responses are discarded after a new query', async (t) => {
  let releaseRerank
  const pendingRerank = new Promise((resolve) => {
    releaseRerank = resolve
  })
  mockIPC((cmd, args) => {
    if (cmd === 'search_semantic') {
      return args.query === 'first'
        ? result('s1', ['first.jpg'])
        : result('s2', ['second.jpg'])
    }
    if (cmd === 'rerank_semantic') return pendingRerank
    if (cmd === 'list_favorite_rels' || cmd === 'clear_semantic_search') return []
    assert.fail('unexpected command ' + cmd)
  })
  t.after(() => {
    resetLibrary()
  })

  resetLibrary()
  setSearchMode('semantic')
  searchText.value = 'first'
  applySearch()
  await flush()
  const rerankPromise = rerankCurrent()
  await flush()
  assert.equal(library.semanticRerankLoading, true)

  searchText.value = 'second'
  applySearch()
  await flush()
  assert.equal(library.semanticSearchId, 's2')
  releaseRerank({
    searchId: 's1',
    items: [{ rootId: 1, rel: 'stale.jpg', name: 'stale.jpg', score: 0.99 }],
    rerankedCount: 1,
    rerankProfileName: 'Rerank',
    imageKey: 'space-a',
  })
  await rerankPromise
  await flush()
  assert.deepEqual(imageItems.value.map((item) => item.rel), ['second.jpg'])
  assert.equal(library.semanticReranked, false)
  assert.equal(library.semanticRerankError, null)
})

test('clearing a semantic search releases the backend snapshot id', async (t) => {
  const cleared = []
  mockIPC((cmd, args) => {
    if (cmd === 'search_semantic') return result('search-1', ['a.jpg'])
    if (cmd === 'clear_semantic_search') {
      cleared.push(args.searchId)
      return null
    }
    if (cmd === 'list_favorite_rels') return []
    if (cmd === 'search_images') return []
    assert.fail('unexpected command ' + cmd)
  })
  t.after(() => {
    resetLibrary()
  })

  resetLibrary()
  setSearchMode('semantic')
  searchText.value = 'cat'
  applySearch()
  await flush()
  setSearchMode('keyword')
  await flush()
  assert.deepEqual(cleared, ['search-1'])
})