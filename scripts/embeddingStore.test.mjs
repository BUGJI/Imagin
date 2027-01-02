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
  activeVerification,
  embedding,
  embeddingProfileId,
  importVerification,
  localConfigFromPack,
  recommendedThresholdFor,
  rerankEnabled,
  rerankMode,
  rerankProfileId,
  rerankReady,
  saveProfile,
  setActiveMinSimilarity,
  thresholdNeedsRecalibration,
  verificationFor,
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
  verifications: [],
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

test('local pack profile follows the model recommended threshold', () => {
  const shared = localConfigFromPack({
    id: 'clip',
    version: '1.0.0',
    displayName: 'Local CLIP',
    dim: 512,
    modalities: ['image', 'text'],
    preprocess: { cropSize: 224 },
  })
  assert.equal(shared.minSimilarity, DEFAULT_MIN_SIMILARITY)
  assert.equal(shared.kind, 'local')
  assert.equal(shared.template.docsUrl, null)

  const calibrated = localConfigFromPack({
    id: 'chinese-clip',
    version: '1.0.0',
    displayName: 'Chinese CLIP',
    dim: 512,
    modalities: ['image', 'text'],
    preprocess: { cropSize: 224 },
    recommendedMinSimilarity: 0.3,
    verificationState: 'qualityVerified',
    qualityVerifiedAt: '2027-01-02T00:00:00Z',
    thresholdCalibration: { recommended: 0.3, source: 'provisional' },
  })
  assert.equal(calibrated.minSimilarity, 0.3)
  assert.equal(calibrated.template.qualityVerifiedAt, '2027-01-02T00:00:00Z')
  assert.deepEqual(calibrated.template.thresholdCalibration, {
    recommended: 0.3,
    source: 'provisional',
  })
})

test('verification state and per-model recommendation drive threshold hints', () => {
  const current = profile(0.36)
  const verification = {
    profileId: 'p1',
    state: 'qualityVerified',
    recommendedMinSimilarity: 0.42,
    thresholdCalibration: { recommended: 0.42, source: 'evaluated' },
    quality: {
      kind: 'quality',
      state: 'qualityVerified',
      verifiedAt: '2027-01-02T00:00:00Z',
      summary: {},
    },
  }
  embedding.catalog = { ...emptyCatalog, profiles: [current], verifications: [verification] }
  embeddingProfileId.value = 'p1'

  assert.equal(verificationFor('p1').profileId, 'p1')
  assert.equal(verificationFor('p1').recommendedMinSimilarity, 0.42)
  assert.equal(verificationFor('missing'), null)
  assert.equal(activeVerification.value.state, 'qualityVerified')
  assert.equal(recommendedThresholdFor(current), 0.42)
  assert.equal(thresholdNeedsRecalibration(current), true)

  const followed = { ...current, config: { ...current.config, minSimilarity: 0.42 } }
  embedding.catalog = { ...emptyCatalog, profiles: [followed], verifications: [verification] }
  assert.equal(thresholdNeedsRecalibration(followed), false)

  // No manual threshold means no recalibration warning, even for a new model.
  const off = { ...current, config: { ...current.config, minSimilarity: null } }
  assert.equal(thresholdNeedsRecalibration(off), false)
  // Without a catalog record, the template recommendation is the fallback.
  embedding.catalog = {
    ...emptyCatalog,
    profiles: [{ ...current, config: { ...current.config, template: { thresholdCalibration: { recommended: 0.3, source: 'provisional' } } } }],
  }
  assert.equal(recommendedThresholdFor(embedding.catalog.profiles[0]), 0.3)
})

test('importing a quality verification refreshes the catalog', async () => {
  const current = profile(0.36)
  let listed = { ...emptyCatalog, profiles: [current] }
  const calls = []
  mockIPC(async (cmd, args) => {
    if (cmd === 'set_setting' || cmd === 'get_settings') return cmd === 'get_settings' ? {} : null
    if (cmd === 'import_embedding_verification') {
      calls.push(args)
      listed = {
        ...listed,
        verifications: [
          {
            profileId: 'p1',
            state: 'qualityVerified',
            recommendedMinSimilarity: 0.42,
          },
        ],
      }
      return listed.verifications[0]
    }
    if (cmd === 'list_embedding_catalog') return listed
    if (cmd === 'embedding_stats') {
      return { profileId: 'p1', profileName: 'Profile', imageKey: 'img', dim: 2, roots: [] }
    }
    assert.fail('unexpected command ' + cmd)
  })
  embedding.catalog = listed
  embeddingProfileId.value = 'p1'
  const artifact = {
    schemaVersion: 1,
    configHash: 'hash',
    model: 'model',
    recommendedMinSimilarity: 0.42,
    verifiedAt: '2027-01-02T00:00:00Z',
    summary: {},
  }
  await importVerification('p1', artifact)
  assert.equal(calls.length, 1)
  assert.equal(calls[0].profileId, 'p1')
  assert.deepEqual(calls[0].artifact, artifact)
  assert.equal(verificationFor('p1').state, 'qualityVerified')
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
