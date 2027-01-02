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

const { library, imageItems, searchText, applySearch, setSearchMode, clearSearch } = await import(
  '../src/stores/library.ts'
)

const flush = async () => {
  for (let i = 0; i < 10; i++) await new Promise((resolve) => setImmediate(resolve))
}

const coverage = { total: 3, usable: 2, pending: 1, failed: 0, refreshFailed: 0 }

test('same query switches search mode, question marks are literal and semantic errors stay isolated', async (t) => {
  const keywordQueries = []
  const semanticQueries = []
  let failSemantic = false
  mockIPC((cmd, args) => {
    if (cmd === 'search_images') {
      keywordQueries.push(args.query)
      return [{ rootId: 1, rel: 'kw.jpg', name: 'kw.jpg' }]
    }
    if (cmd === 'search_semantic') {
      semanticQueries.push(args.query)
      if (failSemantic) throw { code: 'embeddingConsentRequired' }
      return {
        items: [{ rootId: 1, rel: 'sem.jpg', name: 'sem.jpg', score: 0.83 }],
        imageKey: 'space-a',
        searchId: null,
        profileName: 'Preset',
        coverage,
        skippedRoots: [9],
      }
    }
    if (cmd === 'list_favorite_rels') return []
    assert.fail('unexpected command ' + cmd)
  })
  t.after(() => {
    library.searchMode = 'keyword'
    library.query = ''
    library.semanticCoverage = null
    library.semanticError = null
    library.semanticQueried = false
    searchText.value = ''
  })

  library.roots = [{ id: 1, available: true }]
  library.activeRootId = 1
  library.view = 'folder'
  library.folder = ''
  library.query = ''
  library.searchMode = 'keyword'
  library.semanticCoverage = null
  library.semanticError = null
  library.semanticQueried = false
  library.total = 0

  searchText.value = 'red?'
  applySearch()
  await flush()
  assert.deepEqual(keywordQueries, ['red?'])
  assert.deepEqual(imageItems.value.map((item) => item.rel), ['kw.jpg'])

  // Switching mode with the same applied query triggers a new search.
  setSearchMode('semantic')
  await flush()
  assert.equal(library.searchMode, 'semantic')
  assert.deepEqual(semanticQueries, ['red?'])
  assert.deepEqual(imageItems.value.map((item) => [item.rel, item.score]), [['sem.jpg', 0.83]])
  assert.equal(library.semanticCoverage?.usable, 2)
  assert.deepEqual(library.semanticSkippedRoots, [9])
  assert.equal(library.semanticError, null)

  setSearchMode('keyword')
  await flush()
  assert.deepEqual(keywordQueries, ['red?', 'red?'])

  clearSearch()
  await flush()
  setSearchMode('semantic')
  failSemantic = true
  searchText.value = 'night street'
  applySearch()
  await flush()
  assert.equal(library.semanticError?.code, 'embeddingConsentRequired')
  assert.deepEqual(imageItems.value, [])
  // Semantic failure must not affect keyword search when switching back.
  failSemantic = false
  setSearchMode('keyword')
  await flush()
  assert.equal(keywordQueries.at(-1), 'night street')
  assert.equal(library.semanticError, null)
})

test('semantic coverage with zero usable vectors distinguishes no index from no match', async (t) => {
  mockIPC((cmd) => {
    if (cmd === 'search_semantic') {
      return {
        items: [],
        imageKey: 'space-a',
        searchId: null,
        profileName: 'Preset',
        coverage: { total: 4, usable: 0, pending: 4, failed: 0, refreshFailed: 0 },
        skippedRoots: [],
      }
    }
    if (cmd === 'list_favorite_rels') return []
    assert.fail('unexpected command ' + cmd)
  })
  t.after(() => {
    library.searchMode = 'keyword'
    library.query = ''
    library.semanticCoverage = null
    library.semanticQueried = false
    searchText.value = ''
  })
  library.roots = [{ id: 1, available: true }]
  library.activeRootId = 1
  library.view = 'folder'
  library.query = ''
  library.searchMode = 'keyword'
  library.semanticCoverage = null
  library.semanticQueried = false
  setSearchMode('semantic')
  searchText.value = 'sunset'
  applySearch()
  await flush()
  assert.deepEqual(imageItems.value, [])
  assert.equal(library.semanticCoverage?.usable, 0)
  assert.equal(library.semanticCoverage?.pending, 4)
  assert.equal(library.semanticQueried, true)
})
