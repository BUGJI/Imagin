import assert from 'node:assert/strict'
import test from 'node:test'
import './registerSource.mjs'

globalThis.window = { setTimeout, clearTimeout }
Object.defineProperty(globalThis, 'localStorage', {
  configurable: true,
  value: { getItem: () => null, setItem() {} },
})

const { embedding } = await import('../src/stores/embedding.ts')
const { t } = await import('../src/i18n/index.ts')
const { embeddingOriginLabel, rerankOriginLabel } = await import(
  '../src/components/settings/embedding/helpers.ts'
)

function embeddingProfile(config) {
  return {
    id: 'p1',
    kind: config.kind ?? 'remote',
    name: 'Profile',
    revision: 1,
    imageKey: 'img',
    textKey: 'txt',
    config: {
      source: 'custom',
      template: { request: { url: 'https://api.example.com/v1/embed' } },
      ...config,
    },
    hasApiKey: true,
    createdAt: 0,
    updatedAt: 0,
  }
}

function rerankProfile(url) {
  return {
    id: 'r1',
    name: 'Rerank',
    revision: 1,
    config: {
      template: { request: { url } },
    },
    hasApiKey: true,
    createdAt: 0,
    updatedAt: 0,
  }
}

test('embedding origin label prefers catalog pack, then snapshot name, then local fallback', () => {
  const localPack = {
    id: 'clip',
    version: '1.0.0',
    displayName: 'Snapshot Name',
  }
  embedding.catalog = {
    embeddingPresets: [],
    rerankPresets: [],
    localPacks: [{ id: 'clip', version: '1.0.0', displayName: 'Catalog Name', installed: true }],
    profiles: [],
    rerankProfiles: [],
    savedTemplates: [],
    grants: [],
  }

  assert.equal(
    embeddingOriginLabel(
      embeddingProfile({ kind: 'local', localPack, template: { request: { url: '' } } }),
    ),
    'Catalog Name',
  )

  embedding.catalog.localPacks = []
  assert.equal(
    embeddingOriginLabel(
      embeddingProfile({ kind: 'local', localPack, template: { request: { url: '' } } }),
    ),
    'Snapshot Name',
  )

  embedding.catalog = null
  assert.equal(
    embeddingOriginLabel(
      embeddingProfile({
        kind: 'local',
        localPack: null,
        template: { request: { url: '' } },
      }),
    ),
    t('embedding.local'),
  )
})

test('remote origin labels return origin for valid URLs and raw text for invalid URLs', () => {
  const validEmbedding = embeddingProfile({
    template: { request: { url: 'https://api.example.com:8443/v1/embed?x=1' } },
  })
  assert.equal(embeddingOriginLabel(validEmbedding), 'https://api.example.com:8443')

  const invalidEmbedding = embeddingProfile({
    template: { request: { url: 'not a url' } },
  })
  assert.equal(embeddingOriginLabel(invalidEmbedding), 'not a url')

  assert.equal(
    rerankOriginLabel(rerankProfile('https://rerank.example.com/v1/rerank#top')),
    'https://rerank.example.com',
  )
  assert.equal(rerankOriginLabel(rerankProfile('//missing-scheme')), '//missing-scheme')
})
