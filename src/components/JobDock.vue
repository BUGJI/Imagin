<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ChevronDown, ChevronUp, LoaderCircle, Pause } from 'lucide-vue-next'

import { t } from '../i18n'
import type { JobSettingsSection } from '../composables/useJobView'
import { useJobView } from '../composables/useJobView'
import { minimizedJob } from '../stores/job'
import JobStatusCard from './JobStatusCard.vue'

const emit = defineEmits<{
  (e: 'open-settings', section: JobSettingsSection): void
}>()

const visible = computed(() => minimizedJob.value !== null)
const collapsed = ref(false)

const { modeLabel, paused, percent, indeterminate } = useJobView()

watch(
  () => {
    const running = minimizedJob.value
    return running ? `${running.rootId}:${running.mode}` : ''
  },
  (id) => {
    if (id) collapsed.value = false
  },
)

function onOpenSettings(section: JobSettingsSection): void {
  emit('open-settings', section)
}
</script>

<template>
  <Transition name="job-dock">
    <aside
      v-if="visible"
      class="job-dock"
      :aria-label="t('jobDock.regionLabel')"
    >
      <button
        v-if="collapsed"
        type="button"
        class="job-dock-pill"
        :title="t('jobDock.expand')"
        :aria-label="t('jobDock.expand')"
        :aria-expanded="false"
        @click="collapsed = false"
      >
        <Pause v-if="paused" :size="14" class="job-dock-pill-icon" />
        <LoaderCircle v-else :size="14" class="spinning job-dock-pill-icon" />
        <span class="job-dock-pill-label">{{ modeLabel }}</span>
        <span v-if="!indeterminate" class="job-dock-pill-percent">{{ percent }}%</span>
        <ChevronUp :size="14" />
      </button>
      <JobStatusCard v-else @open-settings="onOpenSettings">
        <template #header-actions>
          <el-button
            text
            circle
            size="small"
            class="job-dock-collapse"
            :title="t('jobDock.collapse')"
            :aria-label="t('jobDock.collapse')"
            :aria-expanded="true"
            @click="collapsed = true"
          >
            <ChevronDown :size="15" />
          </el-button>
        </template>
      </JobStatusCard>
    </aside>
  </Transition>
</template>
