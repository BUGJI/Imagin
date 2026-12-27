<script setup lang="ts">
import { defineAsyncComponent, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import {
  FolderOpen,
  FolderPlus,
  ImageOff,
  RefreshCw,
  Star,
  Tag,
  Upload,
  X,
} from 'lucide-vue-next'

import type { RootInfo } from './api/types'
import type { SettingsSection } from './types/settings'
import CloseConfirmDialog from './components/CloseConfirmDialog.vue'
import ConfirmDialog from './components/ConfirmDialog.vue'
import ImageGrid from './components/ImageGrid.vue'
import JobOverlay from './components/JobOverlay.vue'
import Lightbox from './components/Lightbox.vue'
import RemoveRootDialog from './components/RemoveRootDialog.vue'
import RootManagerDialog from './components/RootManagerDialog.vue'
import Sidebar from './components/Sidebar.vue'
import TitleBar from './components/TitleBar.vue'
import Toolbar from './components/Toolbar.vue'
import { addFolderFlow, addingFolder } from './stores/actions'
import { removeRootAndCleanup } from './stores/coordinator'
import { enqueue, initJob, job } from './stores/job'
import {
  activeRoot,
  bootLibrary,
  clearSearch,
  exitSpecialView,
  imageItems,
  library,
  selectFolder,
} from './stores/library'
import { sidebarCollapsed } from './stores/preferences'
import { recheckRootPath } from './stores/rootActions'
import { rootManagerOpen } from './stores/rootManager'
import { rootDisplayName, touchRecentRoot } from './stores/rootPrefs'
import { errorText, toast } from './stores/toast'
import {
  cancelClosePrompt,
  closePromptBusy,
  closePromptOpen,
  customTitlebarVisible,
  resolveClosePrompt,
} from './stores/window'

const SettingsDialog = defineAsyncComponent(() => import('./components/SettingsDialog.vue'))

const booting = ref(true)
const bootError = ref('')
const lightboxOpen = ref(false)
const lightboxIndex = ref(0)
const settingsOpen = ref(false)
const settingsSection = ref<SettingsSection>('theme')
const rebuildTarget = ref<RootInfo | null>(null)
const rootToRemove = ref<RootInfo | null>(null)
const removing = ref(false)
const dragActive = ref(false)

const toolbarRef = ref<InstanceType<typeof Toolbar> | null>(null)
const gridRef = ref<InstanceType<typeof ImageGrid> | null>(null)

let unlistenDrag: (() => void) | null = null

async function boot(): Promise<void> {
  booting.value = true
  bootError.value = ''
  try {
    await initJob()
    await bootLibrary()
  } catch (err) {
    bootError.value = errorText(err)
    toast.error(err)
  } finally {
    booting.value = false
  }
}

async function handleDroppedPaths(paths: string[]): Promise<void> {
  for (const path of paths) {
    await addFolderFlow(path)
  }
}

function setupDragDrop(): void {
  getCurrentWebview()
    .onDragDropEvent((event) => {
      const payload = event.payload
      if (payload.type === 'enter' || payload.type === 'over') {
        dragActive.value = true
      } else if (payload.type === 'leave') {
        dragActive.value = false
      } else if (payload.type === 'drop') {
        dragActive.value = false
        if (payload.paths.length > 0) void handleDroppedPaths(payload.paths)
      }
    })
    .then((unlisten) => {
      unlistenDrag = unlisten
    })
    .catch((err) => {
      console.error('注册拖放监听失败', err)
    })
}

function onGlobalKeydown(event: KeyboardEvent): void {
  if (!(event.ctrlKey || event.metaKey) || event.altKey) return
  if (event.key.toLowerCase() !== 'f') return
  if (
    lightboxOpen.value ||
    settingsOpen.value ||
    rebuildTarget.value ||
    rootToRemove.value ||
    job.running !== null ||
    !library.booted ||
    !activeRoot.value
  ) {
    return
  }
  event.preventDefault()
  toolbarRef.value?.focusSearch()
}

onMounted(() => {
  void boot()
  setupDragDrop()
  window.addEventListener('keydown', onGlobalKeydown)
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onGlobalKeydown)
  unlistenDrag?.()
  unlistenDrag = null
})

watch(
  () => library.activeRootId,
  () => {
    lightboxOpen.value = false
    const root = activeRoot.value
    if (root) touchRecentRoot(root.path)
  },
)

watch(
  () => imageItems.value.length,
  (length) => {
    if (length === 0) {
      lightboxOpen.value = false
    } else if (lightboxIndex.value >= length) {
      lightboxIndex.value = length - 1
    }
  },
)

function onOpenLightbox(index: number): void {
  lightboxIndex.value = index
  lightboxOpen.value = true
}

function onCloseLightbox(): void {
  lightboxOpen.value = false
  void gridRef.value?.focusCard(lightboxIndex.value)
}

function onRebuildFromSettings(root?: RootInfo): void {
  settingsOpen.value = false
  rootManagerOpen.value = false
  const target = root ?? activeRoot.value
  if (target && !job.running) rebuildTarget.value = target
}

function openSettings(section: SettingsSection = 'theme'): void {
  settingsSection.value = section
  settingsOpen.value = true
}

function confirmRebuild(): void {
  const target = rebuildTarget.value
  if (!target) return
  rebuildTarget.value = null
  if (enqueue(target.id, 'rebuild')) {
    toast.info(`开始重建「${rootDisplayName(target)}」缩略图缓存`)
  }
}

function onRemoveRequest(root: RootInfo): void {
  rootToRemove.value = root
}

async function confirmRemove(deleteCache: boolean): Promise<void> {
  const root = rootToRemove.value
  if (!root) return
  removing.value = true
  try {
    await removeRootAndCleanup(root.id, deleteCache && root.available)
    toast.success(`已移除「${rootDisplayName(root)}」`)
    rootToRemove.value = null
  } catch (err) {
    toast.error(err)
    // 若后端已完成移除（仅删除缓存目录失败），关闭对话框；否则保留以便用户取消任务后重试
    if (!library.roots.some((item) => item.id === root.id)) {
      rootToRemove.value = null
    }
  } finally {
    removing.value = false
  }
}

function startActiveScan(): void {
  const root = activeRoot.value
  if (root?.available && !job.running) enqueue(root.id, 'update')
}

function onClosePromptMinimize(remember: boolean): void {
  void resolveClosePrompt('minimizeToTray', remember)
}

function onClosePromptClose(remember: boolean): void {
  void resolveClosePrompt('close', remember)
}
</script>

<template>
  <div class="app-shell">
    <TitleBar v-if="customTitlebarVisible" />

    <div class="app-body">
      <Sidebar
        v-show="!sidebarCollapsed"
        @open-settings="openSettings"
        @remove="onRemoveRequest"
        @rebuild="onRebuildFromSettings"
      />

      <main class="main-panel">
        <Toolbar
          ref="toolbarRef"
          :sidebar-collapsed="sidebarCollapsed"
          @toggle-sidebar="sidebarCollapsed = !sidebarCollapsed"
          @open-settings="openSettings()"
        />

        <section class="content">
          <div v-if="booting" class="state-screen">
            <span class="spinner"></span>
            <p>正在载入图库</p>
          </div>

          <div v-else-if="bootError" class="state-screen error">
            <ImageOff :size="36" />
            <h3>启动失败</h3>
            <p>{{ bootError }}</p>
            <el-button type="primary" @click="boot">重试</el-button>
          </div>

          <div v-else-if="!activeRoot" class="state-screen welcome">
            <div class="welcome-art">
              <FolderPlus :size="28" />
            </div>
            <h2>添加本地文件夹</h2>
            <p>选择文件夹，或直接拖入窗口。</p>
            <el-button type="primary" size="large" :loading="addingFolder" @click="addFolderFlow()">
              <FolderPlus v-if="!addingFolder" :size="18" />
              <span>添加文件夹</span>
            </el-button>
          </div>

          <template v-else>
            <div v-if="library.loadingImages && imageItems.length === 0" class="state-screen">
              <span class="spinner"></span>
              <p>正在载入图片</p>
            </div>

            <div v-else-if="imageItems.length === 0" class="state-screen">
              <template v-if="!activeRoot.available && !library.query">
                <div class="state-icon">
                  <FolderOpen :size="34" />
                </div>
                <h3>「{{ rootDisplayName(activeRoot) }}」路径不可用</h3>
                <p>请确认文件夹仍在原位置，或重新连接存储设备。</p>
                <el-button type="primary" @click="activeRoot && recheckRootPath(activeRoot)">
                  <RefreshCw :size="15" />
                  <span>重新检测路径</span>
                </el-button>
              </template>
              <template v-else-if="library.view === 'favorites'">
                <div class="state-icon fav">
                  <Star :size="34" />
                </div>
                <h3>暂无收藏</h3>
                <p>按 <kbd>S</kbd> 收藏，或点击卡片星标。</p>
                <el-button @click="exitSpecialView">
                  <FolderOpen :size="15" />
                  <span>浏览全部图片</span>
                </el-button>
              </template>
              <template v-else-if="library.view === 'tag'">
                <div class="state-icon">
                  <Tag :size="34" />
                </div>
                <h3>标签「{{ library.activeTagName }}」暂无图片</h3>
                <p>在灯箱中为图片添加标签。</p>
                <el-button @click="exitSpecialView">
                  <FolderOpen :size="15" />
                  <span>浏览全部图片</span>
                </el-button>
              </template>
              <template v-else>
                <div class="state-icon">
                  <ImageOff v-if="library.query || library.folder" :size="34" />
                  <FolderOpen v-else :size="34" />
                </div>
                <template v-if="library.query">
                  <h3>无匹配图片</h3>
                  <p>没有匹配「{{ library.query }}」的文件（支持 <code>*</code> / <code>?</code> 通配符）。</p>
                  <el-button @click="clearSearch">
                    <X :size="15" />
                    <span>清除搜索</span>
                  </el-button>
                </template>
                <template v-else-if="library.folder">
                  <h3>「{{ library.folder }}」暂无图片</h3>
                  <div class="state-actions">
                    <el-button @click="selectFolder('')">
                      <FolderOpen :size="15" />
                      <span>查看全部图片</span>
                    </el-button>
                    <el-button type="primary" :disabled="!!job.running" @click="startActiveScan">
                      <RefreshCw :size="15" />
                      <span>扫描并建立缓存</span>
                    </el-button>
                  </div>
                </template>
                <template v-else>
                  <h3>暂无图片</h3>
                  <el-button type="primary" :loading="!!job.running" @click="startActiveScan">
                    <RefreshCw v-if="!job.running" :size="15" />
                    <span>扫描并建立缓存</span>
                  </el-button>
                </template>
              </template>
            </div>

            <ImageGrid v-else ref="gridRef" :root-id="activeRoot.id" @open="onOpenLightbox" />

            <Transition name="fade">
              <div
                v-if="library.loadingImages && imageItems.length > 0"
                class="content-loading"
                role="status"
              >
                <span class="spinner small"></span>
                <span>正在刷新列表</span>
              </div>
            </Transition>
          </template>

          <Transition name="fade">
            <div v-if="dragActive" class="drop-overlay" aria-hidden="true">
              <div class="drop-card">
                <Upload :size="34" />
                <span>松开以添加文件夹</span>
              </div>
            </div>
          </Transition>
        </section>
      </main>
    </div>

    <Lightbox
      v-if="lightboxOpen && activeRoot && !job.running"
      :items="imageItems"
      :root-id="activeRoot.id"
      :index="lightboxIndex"
      @update:index="lightboxIndex = $event"
      @close="onCloseLightbox"
    />

    <SettingsDialog
      v-if="settingsOpen"
      :section="settingsSection"
      @close="settingsOpen = false"
      @rebuild="onRebuildFromSettings"
    />

    <CloseConfirmDialog
      v-if="closePromptOpen"
      :busy="closePromptBusy"
      @minimize="onClosePromptMinimize"
      @close="onClosePromptClose"
      @cancel="cancelClosePrompt"
    />

    <ConfirmDialog
      v-if="rebuildTarget"
      title="重建缩略图缓存"
      :message="`重建「${rootDisplayName(rebuildTarget)}」的 ${rebuildTarget.imageCount} 张缩略图并覆盖已有缓存？`"
      confirm-text="开始重建"
      @confirm="confirmRebuild"
      @cancel="rebuildTarget = null"
    />

    <RemoveRootDialog
      v-if="rootToRemove"
      :root="rootToRemove"
      :busy="removing"
      @close="rootToRemove = null"
      @confirm="confirmRemove"
    />

    <RootManagerDialog
      v-if="rootManagerOpen"
      @close="rootManagerOpen = false"
      @remove="onRemoveRequest"
      @rebuild="onRebuildFromSettings"
    />

    <JobOverlay />
  </div>
</template>
