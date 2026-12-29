<template>
  <template v-if="overview">
    <span v-if="hint" id="resg-overview-hint" class="resg-hint" role="status">{{ hint }}</span>
    <NButton v-if="readState === 'failed'" size="small" aria-describedby="resg-overview-hint" @click="loadSnapshot">
      {{ t('settings.multiWindow.resgWindow.retry') }}
    </NButton>
    <NButton v-else type="primary" size="small" :disabled="!canShow" :loading="busy"
      :aria-describedby="hint ? 'resg-overview-hint' : undefined" @click="show">
      {{ t(canShow && snapshot.status === 'error' ? 'settings.multiWindow.resgWindow.retry' : 'titlebar.actions.resgWindow') }}
    </NButton>
  </template>
  <NTooltip v-else :z-index="75000">
    <template #trigger>
      <div
        class="resg-button-outer"
        :class="{ 'opacity-45': !canAct || busy }"
        :aria-label="tooltip"
        :aria-disabled="!canAct || busy"
        :aria-busy="busy || readState === 'checking'"
        role="button"
        tabindex="0"
        @click="show"
        @keydown.enter="show"
        @keydown.space.prevent="show"
      >
        <div class="resg-button-inner text-[11px] font-semibold tracking-tight">
          <NSpin v-if="busy" :size="14" />
          <span v-else>RESG</span>
        </div>
      </div>
    </template>
    {{ tooltip }}
  </NTooltip>
</template>

<script setup lang="ts">
import { useInstance } from '@renderer-shared/shards'
import { AkariIpcRenderer } from '@renderer-shared/shards/ipc'
import { useTranslation } from 'i18next-vue'
import { NButton, NSpin, NTooltip, useMessage } from 'naive-ui'
import { computed, onMounted, reactive, ref } from 'vue'

type ResgSnapshot = {
  enabled: boolean
  autoShow: boolean
  alwaysOnTop: boolean
  visible: boolean
  available: boolean
  championId: number
  status: 'disabled' | 'waiting' | 'loading' | 'ready' | 'error'
  error: string | null
}

const NAMESPACE = 'window-manager-main/resg-window'
defineProps<{ overview?: boolean }>()
const ipc = useInstance(AkariIpcRenderer)
const { t } = useTranslation()
const message = useMessage()
const busy = ref(false)
const snapshot = reactive<ResgSnapshot>({
  enabled: false,
  autoShow: true,
  alwaysOnTop: false,
  visible: false,
  available: false,
  championId: 0,
  status: 'disabled',
  error: null
})
const revision = ref(0)
let requestId = 0
const readState = ref<'checking' | 'loaded' | 'failed'>('checking')
const canShow = computed(() => readState.value === 'loaded' && snapshot.enabled && snapshot.available)
const canAct = computed(() => canShow.value || readState.value === 'failed')
const hint = computed(() => {
  if (readState.value === 'checking') return t('settings.multiWindow.resgWindow.checking')
  if (readState.value === 'failed') return t('settings.multiWindow.resgWindow.readFailed')
  if (!snapshot.enabled) return t('settings.multiWindow.resgWindow.enableFirst')
  if (!snapshot.available) return t('settings.multiWindow.resgWindow.needChampion')
  if (snapshot.status === 'error') return t('settings.multiWindow.resgWindow.pageFailed')
  return ''
})
const tooltip = computed(() => {
  if (!hint.value) return t('titlebar.actions.resgWindow')
  return canAct.value ? hint.value + ' ' + t('settings.multiWindow.resgWindow.retry') : hint.value
})

const show = async () => {
  if (readState.value === 'failed') return loadSnapshot()
  if (!canShow.value || busy.value) return
  const currentRequestId = ++requestId
  const requestRevision = revision.value
  busy.value = true
  try {
    const next = await ipc.call<ResgSnapshot>(NAMESPACE, snapshot.status === 'error' ? 'retry' : 'show')
    if (currentRequestId === requestId && requestRevision === revision.value) {
      Object.assign(snapshot, next)
    }
  } catch {
    message.error(t('settings.multiWindow.resgWindow.genericError'))
  } finally {
    busy.value = false
  }
}

ipc.onEventVue(NAMESPACE, 'changed', (next: ResgSnapshot) => {
  revision.value += 1
  Object.assign(snapshot, next)
  readState.value = 'loaded'
})

async function loadSnapshot() {
  readState.value = 'checking'
  const requestRevision = revision.value
  const currentRequestId = ++requestId
  try {
    const next = await ipc.call<ResgSnapshot>(NAMESPACE, 'getSnapshot')
    if (currentRequestId === requestId && revision.value === requestRevision) {
      Object.assign(snapshot, next)
      readState.value = 'loaded'
    }
  } catch {
    if (currentRequestId === requestId && revision.value === requestRevision) readState.value = 'failed'
  }
}

onMounted(loadSnapshot)
</script>

<style scoped>
@reference '@renderer-shared/assets/css/tailwind.css';

.resg-hint {
  grid-column: 1 / -1;
  max-width: min(275px, 75vw);
  line-height: 1.5;
  white-space: normal;
}

.resg-button-outer[aria-disabled='true'] { cursor: not-allowed; }
.resg-button-outer {
  display: flex;
  justify-content: center;
  align-items: center;
  width: 32px;
  height: 100%;
  cursor: pointer;
  -webkit-app-region: no-drag;
}

.resg-button-inner {
  padding: 4px;
  border-radius: 2px;
  color: var(--la-color-text-primary);
  transition:
    background-color 0.3s,
    color 0.3s;
}

.resg-button-outer:hover .resg-button-inner {
  background-color: color-mix(in srgb, var(--la-color-text-primary) 15%, transparent);
}

</style>
