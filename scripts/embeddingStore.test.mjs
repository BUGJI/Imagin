import assert from 'node:assert/strict'
import test from 'node:test'
import { mockIPC } from '@tauri-apps/api/mocks'
import './registerSource.mjs'

globalThis.window = { setTimeout, clearTimeout }
Object.defineProperty(globalThis, 'localStorage', {
  configurable: true,
  value: { getItem: () => null, setItem() {} },
})

const {
  embedding,
  embeddingProfileId,
  localConfigFromPack,
  rerankEnabled,
  rerankMode,
  rerankProfileId,
  rerankReady,
  saveProfile,
  setActiveMinSimilarity,
} = await import('../src/stores/embedding.ts')
const { library } = await import('../src/stores/library.ts')
const { DEFAULT_MIN_SIMILARITY } = await import('../src/utils/minSimilarity.ts')

const emptyCatalog = {
  embeddingPresets: [],
  rerankPresets: [],
  localPacks: [],
  profiles: [],
  rerankProfiles: [],
  savedTemplates: [],
  grants: [],
}

function profile(minSimilarity = DEFAULT_MIN_SIMILARITY) {
  return {
    id: 'p1',
    kind: 'remote',
    name: 'Profile',
    revision: 1,
    imageKey: 'img',
    textKey: 'txt',
    config: {
      kind: 'remote',
      source: 'custom',
      template: { request: { url: 'https://api.example.com/v1/embed' } },
      model: 'model',
      deploymentRevision: '1',
      dim: 2,
      queryInstruction: '',
      docInstruction: '',
      maxSide: 224,
      format: 'jpeg',
      quality: 85,
      minSimilarity,
      localPack: null,
    },
    hasApiKey: true,
    createdAt: 0,
    updatedAt: 0,
  }
}

function installMock(initialProfile, overrides = {}) {
  let current = initialProfile
  const calls = { save: [], semantic: 0 }
  mockIPC(async (cmd, args) => {
    if (cmd === 'set_setting' || cmd === 'get_settings') return cmd === 'get_settings' ? {} : null
    if (cmd === 'save_embedding_profile') {
      calls.save.push(args.input)
      current = {
        ...current,
        name: args.input.name,
        config: JSON.parse(JSON.stringify(args.input.config)),
      }
      return {
        profile: current,
        imageKeyChanged: false,
        textKeyChanged: false,
        needsRebuild: false,
      }
    }
    if (cmd === 'list_embedding_catalog') {
      return { ...emptyCatalog, profiles: [current], ...overrides.catalog }
    }
    if (cmd === 'embedding_stats') {
      return { profileId: current.id, profileName: current.name, imageKey: 'img', dim: 2, roots: [] }
    }
    if (cmd === 'search_semantic') {
      calls.semantic++
      return {
        items: [],
        imageKey: 'img',
        searchId: null,
        profileName: 'Profile',
        coverage: { total: 0, usable: 0, pending: 0, failed: 0, refreshFailed: 0 },
        skippedRoots: [],
      }
    }
    if (cmd === 'list_favorite_rels') return []
    assert.fail('unexpected command ' + cmd)
  })
  return {
    calls,
    profile: () => current,
  }
}

test('local pack profile defaults to the shared minimum similarity', () => {
  const config = localConfigFromPack({
    id: 'clip',
    version: '1.0.0',
    displayName: 'Local CLIP',
    dim: 512,
    modalities: ['image', 'text'],
    preprocess: { cropSize: 224 },
  })
  assert.equal(config.minSimilarity, DEFAULT_MIN_SIMILARITY)
  assert.equal(config.kind, 'local')
  assert.equal(config.template.docsUrl, null)
})

test('saving a threshold-only change saves it and refreshes an active semantic search', async () => {
  const current = profile(0.36)
  const mock = installMock(current)
  embedding.catalog = { ...emptyCatalog, profiles: [current] }
  embeddingProfileId.value = 'p1'
  library.searchMode = 'semantic'
  library.query = ''
  library.semanticError = 'old error'

  await saveProfile({
    id: 'p1',
    name: 'Profile',
    config: { ...current.config, minSimilarity: 0.45 },
  })

  assert.equal(mock.calls.save.at(-1).config.minSimilarity, 0.45)
  assert.equal(library.semanticError, null, 'threshold change should refresh semantic search')

  // Saving the same threshold again should not refresh semantic search.
  library.semanticError = 'keep me'
  await saveProfile({
    id: 'p1',
    name: 'Profile',
    config: { ...mock.profile().config, minSimilarity: 0.45 },
  })
  assert.equal(library.semanticError, 'keep me')
})

test('setActiveMinSimilarity skips unchanged values and allows turning filtering off', async () => {
  const current = profile(0.45)
  const mock = installMock(current)
  embedding.catalog = { ...emptyCatalog, profiles: [current] }
  embeddingProfileId.value = 'p1'

  await setActiveMinSimilarity(0.45)
  assert.equal(mock.calls.save.length, 0)

  await setActiveMinSimilarity(null)
  assert.equal(mock.calls.save.length, 1)
  assert.equal(mock.calls.save[0].config.minSimilarity, null)

  await setActiveMinSimilarity(null)
  assert.equal(mock.calls.save.length, 1)
})

test('rerankReady requires the rerank toggle, a non-off mode and a keyed profile', () => {
  mockIPC(async (cmd) => {
    if (cmd === 'set_setting') return null
    assert.fail('unexpected command ' + cmd)
  })
  const rerank = {
    id: 'r1',
    name: 'Rerank',
    revision: 1,
    config: {},
    hasApiKey: true,
    createdAt: 0,
    updatedAt: 0,
  }
  embedding.catalog = { ...emptyCatalog, rerankProfiles: [rerank] }
  rerankProfileId.value = 'r1'
  rerankMode.value = 'manual'

  rerankEnabled.value = false
  assert.equal(rerankReady.value, false)

  rerankEnabled.value = true
  assert.equal(rerankReady.value, true)

  rerankMode.value = 'off'
  assert.equal(rerankReady.value, false)

  rerankMode.value = 'auto'
  embedding.catalog.rerankProfiles[0].hasApiKey = false
  assert.equal(rerankReady.value, false)
})
