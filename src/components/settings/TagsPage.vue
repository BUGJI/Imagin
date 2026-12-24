<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ElMessageBox } from 'element-plus'
import { Images, Pencil, Plus, Tag as TagIcon, Trash2 } from 'lucide-vue-next'

import { clearAllFavorites, favorites } from '../../stores/favorites'
import {
  activeRoot,
  enterTag,
  exitSpecialView,
  library,
  reloadCurrentView,
} from '../../stores/library'
import { favoritesEnabled, tagsEnabled } from '../../stores/preferences'
import { createTag, deleteTag, renameTag, tagState } from '../../stores/tags'
import { toast } from '../../stores/toast'
import SettingCard from './SettingCard.vue'
import SettingPageHeader from './SettingPageHeader.vue'
import SettingRow from './SettingRow.vue'

const emit = defineEmits<{
  (e: 'close'): void
}>()

const rootId = computed(() => library.activeRootId)

watch(favoritesEnabled, (value) => {
  if (!value && library.view === 'favorites') void exitSpecialView()
})
watch(tagsEnabled, (value) => {
  if (!value && library.view === 'tag') void exitSpecialView()
})

const newTagName = ref('')
const tagBusy = ref(false)

async function onAddTag(): Promise<void> {
  const rid = rootId.value
  if (rid === null || tagBusy.value) return
  const name = newTagName.value.trim()
  if (!name) return
  tagBusy.value = true
  const tag = await createTag(rid, name)
  tagBusy.value = false
  if (tag) {
    newTagName.value = ''
    toast.success(`已创建标签「${tag.name}」`)
  }
}

async function onRenameTag(tag: { id: number; name: string }): Promise<void> {
  try {
    const { value } = await ElMessageBox.prompt('输入新名称', '重命名标签', {
      inputValue: tag.name,
      confirmButtonText: '保存',
      cancelButtonText: '取消',
      inputValidator: (v: string) => (v && v.trim() ? true : '名称不能为空'),
    })
    const updated = await renameTag(tag.id, value)
    if (!updated) return
    if (library.view === 'tag' && library.activeTagId === tag.id) {
      library.activeTagName = updated.name
    }
    toast.success(`已重命名为「${updated.name}」`)
  } catch {
    // 用户取消
  }
}

async function onDeleteTag(tag: { id: number; name: string }): Promise<void> {
  try {
    await ElMessageBox.confirm(
      `删除标签「${tag.name}」？将从所有图片上移除该标签，不删除图片。`,
      '删除标签',
      {
        type: 'warning',
        confirmButtonText: '删除',
        cancelButtonText: '取消',
        confirmButtonClass: 'el-button--danger',
      },
    )
  } catch {
    return
  }
  const ok = await deleteTag(tag.id)
  if (!ok) return
  toast.success(`已删除标签「${tag.name}」`)
  if (library.view === 'tag' && library.activeTagId === tag.id) {
    await exitSpecialView()
  } else if (library.view === 'tag') {
    await reloadCurrentView()
  }
}

async function onClearFavorites(): Promise<void> {
  const rid = rootId.value
  if (rid === null) return
  try {
    await ElMessageBox.confirm(
      `清空「${activeRoot.value?.name ?? ''}」的全部收藏？`,
      '清空收藏',
      {
        type: 'warning',
        confirmButtonText: '清空',
        cancelButtonText: '取消',
        confirmButtonClass: 'el-button--danger',
      },
    )
  } catch {
    return
  }
  const ok = await clearAllFavorites(rid)
  if (!ok) return
  toast.success('已清空收藏')
  if (library.view === 'favorites') await reloadCurrentView()
}

function viewTag(tag: { id: number; name: string }): void {
  emit('close')
  void enterTag(tag.id, tag.name)
}
</script>

<template>
  <div class="settings-section">
    <SettingPageHeader
      title="收藏与标签"
      desc="收藏与标签按文件夹隔离，保存在应用数据库中。"
      :keys="['favoritesEnabled', 'tagsEnabled']"
    />

    <SettingCard title="收藏">
      <SettingRow label="收藏功能" desc="侧栏显示收藏入口，卡片与灯箱可切换收藏">
        <el-switch v-model="favoritesEnabled" aria-label="收藏功能" />
      </SettingRow>
      <SettingRow label="当前文件夹收藏">
        <template #desc>
          {{ activeRoot ? `${activeRoot.name} · ${favorites.items.length} 张收藏` : '未选择文件夹' }}
        </template>
        <el-button
          type="danger"
          plain
          size="small"
          :disabled="!activeRoot || favorites.items.length === 0"
          @click="onClearFavorites"
        >
          <Trash2 :size="14" />
          <span>清空收藏</span>
        </el-button>
      </SettingRow>
    </SettingCard>

    <SettingCard title="标签">
      <SettingRow label="标签功能" desc="侧栏显示标签列表，灯箱中可添加标签">
        <el-switch v-model="tagsEnabled" aria-label="标签功能" />
      </SettingRow>

      <template v-if="activeRoot">
        <div class="tag-add-row">
          <el-input
            v-model="newTagName"
            placeholder="输入标签名称"
            maxlength="48"
            clearable
            :disabled="!tagsEnabled"
            @keyup.enter="onAddTag"
          >
            <template #prefix>
              <el-icon><TagIcon :size="14" /></el-icon>
            </template>
          </el-input>
          <el-button
            type="primary"
            :loading="tagBusy"
            :disabled="!tagsEnabled || !newTagName.trim()"
            @click="onAddTag"
          >
            <Plus v-if="!tagBusy" :size="14" />
            <span>新建标签</span>
          </el-button>
        </div>

        <div v-if="tagState.tags.length" class="tag-manage-list">
          <div v-for="tag in tagState.tags" :key="tag.id" class="tag-manage-item">
            <TagIcon :size="14" class="tag-manage-icon" />
            <span class="tag-manage-name" :title="tag.name">{{ tag.name }}</span>
            <span class="tag-manage-count">{{ tag.count }} 张</span>
            <el-tooltip content="查看图片" placement="top" :show-after="300">
              <el-button text circle size="small" aria-label="查看图片" @click="viewTag(tag)">
                <Images :size="14" />
              </el-button>
            </el-tooltip>
            <el-tooltip content="重命名" placement="top" :show-after="300">
              <el-button text circle size="small" aria-label="重命名" @click="onRenameTag(tag)">
                <Pencil :size="14" />
              </el-button>
            </el-tooltip>
            <el-tooltip content="删除" placement="top" :show-after="300">
              <el-button
                text
                circle
                size="small"
                class="tag-delete-btn"
                aria-label="删除"
                @click="onDeleteTag(tag)"
              >
                <Trash2 :size="14" />
              </el-button>
            </el-tooltip>
          </div>
        </div>
        <div v-else class="tag-empty-block">
          暂无标签。在上方新建，或在灯箱中为图片添加。
        </div>
      </template>
      <div v-else class="tag-empty-block">选择文件夹后可管理标签。</div>
    </SettingCard>
  </div>
</template>
