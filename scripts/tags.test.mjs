import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'
import { extname } from 'node:path'
import test from 'node:test'
import { mockIPC } from '@tauri-apps/api/mocks'
import { effectScope, nextTick, ref } from 'vue'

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

const { tagState, loadTags, createTag, renameTag, deleteTag, mergeTags } = await import(
  '../src/stores/tags.ts'
)
const { library } = await import('../src/stores/library.ts')
const { useTagMerge } = await import('../src/composables/useTagMerge.ts')
const {
  NEW_TAG_TARGET,
  createMergeRequest,
  planTagRename,
} = await import('../src/utils/tagMerge.ts')

const tag = (id, name, count = 0) => ({ id, name, count, createdAt: 1 })

function resetState(tags = []) {
  tagState.rootId = 1
  tagState.tags = tags
  library.activeRootId = 1
  library.view = 'folder'
  library.activeTagId = null
  library.activeTagName = ''
}

function mockCommands(commands) {
  mockIPC((cmd, args) => {
    assert.ok(Object.hasOwn(commands, cmd), '未模拟的命令 ' + cmd)
    return commands[cmd](args)
  })
}

test('重命名规划：裁剪名称，撞名时转为合并目标', () => {
  const scenic = tag(1, '风景')
  const night = tag(2, '夜景')
  const tags = [scenic, night]
  assert.deepEqual(planTagRename(tags, scenic, '  新名称  '), {
    kind: 'rename',
    name: '新名称',
  })
  assert.deepEqual(planTagRename(tags, scenic, '  夜景 '), {
    kind: 'merge',
    duplicate: night,
  })
  assert.deepEqual(planTagRename(tags, scenic, ' 风景 '), {
    kind: 'rename',
    name: '风景',
  })
  assert.equal(planTagRename(tags, scenic, '   '), null)
})

test('合并弹窗：单选排除自身，多选默认以首个为合并目标', () => {
  const a = tag(1, 'A')
  const b = tag(2, 'B')
  const c = tag(3, 'C')
  resetState([a, b, c])
  const scope = effectScope()
  const merge = scope.run(() => useTagMerge(() => 1))

  assert.deepEqual(merge.selectedIds.value, [])
  assert.equal(merge.allSelected.value, false)
  assert.equal(merge.someSelected.value, false)
  assert.deepEqual(
    merge.mergeTargetOptions.value.map((item) => item.id),
    [1, 2, 3],
  )

  merge.toggleSelect(1, true)
  merge.toggleSelect(1, true)
  assert.deepEqual(merge.selectedIds.value, [1])
  assert.equal(merge.allSelected.value, false)
  assert.equal(merge.someSelected.value, true)
  assert.deepEqual(
    merge.mergeTargetOptions.value.map((item) => item.id),
    [2, 3],
  )

  merge.toggleSelect(2, true)
  assert.deepEqual(
    merge.mergeTargetOptions.value.map((item) => item.id),
    [1, 2, 3],
  )
  merge.openMergeDialog()
  assert.equal(merge.mergeDialogVisible.value, true)
  assert.equal(merge.mergeTarget.value, 1)
  assert.equal(merge.mergeTargetName.value, 'A')
  assert.deepEqual(
    merge.mergeSourceTags.value.map((item) => item.id),
    [2],
  )
  assert.equal(merge.mergeValid.value, true)

  merge.toggleSelect(2, false)
  assert.deepEqual(merge.selectedIds.value, [1])
  assert.deepEqual(
    merge.mergeTargetOptions.value.map((item) => item.id),
    [2, 3],
  )

  merge.toggleSelectAll(true)
  assert.deepEqual(merge.selectedIds.value, [1, 2, 3])
  assert.equal(merge.allSelected.value, true)
  assert.equal(merge.someSelected.value, false)
  merge.toggleSelectAll(false)
  assert.deepEqual(merge.selectedIds.value, [])
  assert.equal(merge.allSelected.value, false)
  scope.stop()
})

test('新建目标：裁剪名称，已存在名称解析为已有标签，拒绝空名与无源合并', () => {
  const scenic = tag(1, '风景')
  const night = tag(2, '夜景')
  resetState([scenic, night])
  const scope = effectScope()
  const merge = scope.run(() => useTagMerge(() => 1))

  merge.toggleSelect(1, true)
  merge.openMergeDialog()
  assert.equal(merge.mergeTarget.value, null)
  assert.equal(merge.mergeValid.value, false)

  merge.mergeTarget.value = NEW_TAG_TARGET
  merge.mergeNewName.value = '   '
  assert.equal(merge.mergeTargetResolved.value, null)
  assert.equal(merge.mergeValid.value, false)
  assert.equal(
    createMergeRequest(tagState.tags, merge.selectedIds.value, merge.mergeTarget.value, merge.mergeNewName.value),
    null,
  )

  merge.mergeNewName.value = ' 夜景 '
  assert.equal(merge.mergeTargetResolved.value?.id, 2)
  assert.equal(merge.mergeTargetName.value, '夜景')
  assert.equal(merge.mergeValid.value, true)
  assert.deepEqual(
    merge.mergeSourceTags.value.map((item) => item.id),
    [1],
  )
  assert.deepEqual(
    createMergeRequest(tagState.tags, merge.selectedIds.value, merge.mergeTarget.value, merge.mergeNewName.value),
    { sourceIds: [1], target: { id: 2 } },
  )

  merge.mergeNewName.value = ' 风景 '
  assert.equal(merge.mergeTargetResolved.value?.id, 1)
  assert.equal(merge.mergeSourceTags.value.length, 0)
  assert.equal(merge.mergeValid.value, false)
  assert.equal(
    createMergeRequest(tagState.tags, merge.selectedIds.value, merge.mergeTarget.value, merge.mergeNewName.value),
    null,
  )

  merge.mergeNewName.value = ' 新标签 '
  assert.equal(merge.mergeTargetResolved.value, null)
  assert.equal(merge.mergeTargetName.value, '新标签')
  assert.equal(merge.mergeValid.value, true)
  assert.deepEqual(
    createMergeRequest(tagState.tags, merge.selectedIds.value, merge.mergeTarget.value, merge.mergeNewName.value),
    { sourceIds: [1], target: { name: '新标签' } },
  )

  merge.toggleSelect(2, true)
  merge.mergeNewName.value = '夜景'
  assert.equal(merge.mergeTargetResolved.value?.id, 2)
  assert.deepEqual(
    merge.mergeSourceTags.value.map((item) => item.id),
    [1],
  )
  assert.deepEqual(
    createMergeRequest(tagState.tags, merge.selectedIds.value, merge.mergeTarget.value, merge.mergeNewName.value),
    { sourceIds: [1], target: { id: 2 } },
  )
  scope.stop()
})

test('标签列表变化与根切换会清理选择、目标与弹窗状态', async () => {
  const a = tag(1, 'A')
  const b = tag(2, 'B')
  const c = tag(3, 'C')
  resetState([a, b, c])
  const root = ref(1)
  const scope = effectScope()
  const merge = scope.run(() => useTagMerge(() => root.value))

  merge.toggleSelect(1, true)
  merge.toggleSelect(2, true)
  merge.openMergeDialog()
  assert.equal(merge.mergeTarget.value, 1)

  merge.mergeTarget.value = 2
  tagState.tags = [a, c]
  await nextTick()
  assert.deepEqual(merge.selectedIds.value, [1])
  assert.equal(merge.mergeTarget.value, null)

  merge.openMergeDialog()
  merge.mergeTarget.value = NEW_TAG_TARGET
  merge.mergeNewName.value = 'X'
  root.value = 2
  await nextTick()
  assert.deepEqual(merge.selectedIds.value, [])
  assert.equal(merge.mergeDialogVisible.value, false)
  assert.equal(merge.mergeTarget.value, null)
  assert.equal(merge.mergeNewName.value, '')
  scope.stop()
})

test('合并确认期间禁止重复提交和关闭，成功后关闭并清空选择', async () => {
  const sourceTag = tag(10, '旧标签', 1)
  const targetTag = tag(20, '新标签', 2)
  resetState([sourceTag, targetTag])
  const pending = Promise.withResolvers()
  let mergeCalls = 0
  mockCommands({
    merge_tags() {
      mergeCalls++
      return pending.promise
    },
    list_tags: () => [targetTag],
  })
  const scope = effectScope()
  const merge = scope.run(() => useTagMerge(() => 1))

  merge.toggleSelect(10, true)
  merge.openMergeDialog()
  merge.mergeTarget.value = 20
  assert.equal(merge.mergeValid.value, true)

  const first = merge.confirmMerge()
  assert.equal(merge.mergeBusy.value, true)
  const second = await merge.confirmMerge()
  assert.equal(second, null)
  assert.equal(mergeCalls, 1)
  merge.closeMergeDialog()
  assert.equal(merge.mergeDialogVisible.value, true)
  merge.onMergeDialogVisible(false)
  assert.equal(merge.mergeDialogVisible.value, true)

  pending.resolve(targetTag)
  const result = await first
  assert.deepEqual(result, { merged: targetTag, sourceCount: 1 })
  assert.equal(merge.mergeBusy.value, false)
  assert.equal(merge.mergeDialogVisible.value, false)
  assert.deepEqual(merge.selectedIds.value, [])
  assert.deepEqual(tagState.tags, [targetTag])
  scope.stop()
})

test('合并失败时保留弹窗与选择并解除忙碌状态', async () => {
  const a = tag(1, 'A')
  const b = tag(2, 'B')
  resetState([a, b])
  let mergeCalls = 0
  mockCommands({
    merge_tags() {
      mergeCalls++
      throw new Error('merge failed')
    },
  })
  const scope = effectScope()
  const merge = scope.run(() => useTagMerge(() => 1))

  merge.toggleSelect(1, true)
  merge.toggleSelect(2, true)
  merge.openMergeDialog()
  assert.equal(merge.mergeTarget.value, 1)

  const result = await merge.confirmMerge()
  assert.equal(result, null)
  assert.equal(mergeCalls, 1)
  assert.equal(merge.mergeBusy.value, false)
  assert.equal(merge.mergeDialogVisible.value, true)
  assert.deepEqual(merge.selectedIds.value, [1, 2])
  assert.deepEqual(tagState.tags, [a, b])
  scope.stop()
})

test('切根后迟到的标签列表响应不会覆盖当前根标签', async () => {
  const staleTags = [tag(1, '根一标签')]
  const currentTags = [tag(2, '根二标签')]
  const stale = Promise.withResolvers()
  mockCommands({
    list_tags: ({ rootId }) => (rootId === 1 ? stale.promise : currentTags),
  })
  tagState.rootId = null
  tagState.tags = []

  const first = loadTags(1)
  await loadTags(2)
  assert.equal(tagState.rootId, 2)
  assert.deepEqual(tagState.tags, currentTags)

  stale.resolve(staleTags)
  await first
  assert.equal(tagState.rootId, 2)
  assert.deepEqual(tagState.tags, currentTags)
})

test('合并进行中切换根，迟到的合并结果不会重新加载或覆盖当前根标签', async () => {
  const a = tag(10, 'A')
  const b = tag(20, 'B')
  const c = tag(30, 'C')
  const pending = Promise.withResolvers()
  const listedRoots = []
  mockCommands({
    list_tags({ rootId }) {
      listedRoots.push(rootId)
      return rootId === 1 ? [a, b] : [c]
    },
    merge_tags: () => pending.promise,
  })
  tagState.rootId = null
  tagState.tags = []

  await loadTags(1)
  const merging = mergeTags(1, [10], { id: 20 })
  await loadTags(2)
  assert.deepEqual(tagState.tags, [c])

  pending.resolve(b)
  await merging
  assert.equal(tagState.rootId, 2)
  assert.deepEqual(tagState.tags, [c])
  assert.deepEqual(listedRoots, [1, 2])
})

test('新建、重命名、删除标签失败时保留当前标签列表', async () => {
  const a = tag(1, 'A')
  const b = tag(2, 'B')
  resetState([a, b])
  let listed = 0
  mockCommands({
    create_tag() {
      throw new Error('create failed')
    },
    rename_tag() {
      throw new Error('rename failed')
    },
    delete_tag() {
      throw new Error('delete failed')
    },
    list_tags() {
      listed++
      return [a, b]
    },
  })

  assert.equal(await createTag(1, 'C'), null)
  assert.equal(await renameTag(1, 'C'), null)
  assert.equal(await deleteTag(1), false)
  assert.equal(listed, 0)
  assert.deepEqual(tagState.tags, [a, b])
})
