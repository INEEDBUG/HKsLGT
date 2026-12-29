<template>
  <div v-if="showAutomaticOptions" class="automatic-update">
    <div class="automatic-update-label">
      <div class="automatic-update-heading">
        <strong>{{ english ? 'Automatic updates' : '自动更新' }}</strong>
        <NPopover trigger="click" placement="top" :width="250">
          <template #trigger>
            <button type="button" class="update-options" :aria-label="english ? 'Automatic update options' : '自动更新选项'">
              {{ english ? 'Options' : '选项' }}
              <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
                <path d="M2 4l4 4 4-4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
            </button>
          </template>
          <p class="update-description">{{ automaticDescription }}</p>
          <NCheckbox
            :checked="automatic.deleteInstaller"
            :disabled="action === 'installing'"
            @update:checked="setAutomaticCleanup"
          >
            {{ english ? 'Delete installer after update' : '更新成功后删除安装包' }}
          </NCheckbox>
        </NPopover>
      </div>
      <p v-if="waitingForIdle" role="status">
        {{ english ? 'Update pending until League is idle' : '发现新版本，等待客户端空闲' }}
      </p>
      <p v-else-if="action === 'preparing'" role="status">
        {{ english ? 'Downloading and verifying the update…' : '正在下载并验证更新…' }}
      </p>
      <p v-else>{{ english ? 'Install updates and restart Toolbox when idle' : '空闲时自动下载安装并重启工具箱' }}</p>
      <NText v-if="preferenceError" type="error" role="alert">
        {{ english ? 'Automatic update settings could not be saved or read.' : '无法保存或读取自动更新设置。' }}
      </NText>
    </div>
    <NSwitch
      :aria-label="english ? 'Automatic updates' : '自动更新'"
      :aria-description="automaticDescription"
      :value="automatic.enabled"
      :disabled="action === 'installing' || (!automatic.enabled && busy)"
      @update:value="setAutomaticEnabled"
    />
  </div>
  <div v-else class="league-update">
    <NButton size="small" :loading="status === 'checking'" :disabled="busy"
      @click="automatic.enabled ? runAutomaticCheck(true) : check()">
      {{ english ? 'Check for Toolbox updates' : '检查工具箱更新' }}
    </NButton>
    <template v-if="update">
      <span class="update-version" role="status">{{ english ? 'Available' : '可用更新' }} {{ update }}</span>
      <NButton
        v-if="manualUpdateAvailable"
        class="update-primary"
        size="small"
        type="primary"
        :loading="action === 'installing'"
        :disabled="busy"
        @click="openInstallConfirmation"
      >
        {{ english ? 'Update now' : '一键更新' }}
      </NButton>
      <NButton v-if="manualUpdateAvailable" size="small" :loading="action === 'downloading'" :disabled="busy"
        @click="openDownload">
        {{ english ? 'Download only' : '仅下载' }}
      </NButton>
    </template>
    <span v-else-if="status === 'current'" role="status">{{ english ? 'Up to date' : '已是最新版本' }}</span>
    <NText v-else-if="status === 'error'" type="error" role="alert">
      {{ english ? 'Update check failed.' : '暂时无法检查更新。' }}
    </NText>
    <span v-if="action === 'installing' && !confirmationVersion" role="status">
      {{ english ? 'Preparing the update…' : '正在准备更新…' }}
    </span>
    <NText v-if="actionError === 'interrupted'" class="update-error" type="warning" role="status">
      {{ english ? 'Could not confirm League is idle. Toolbox stayed open. Retry after the installer closes.' : '暂时无法确认客户端空闲，工具箱保持运行。请等安装器关闭后再重试。' }}
    </NText>
    <NText v-else-if="actionError" class="update-error" type="error" role="alert">
      {{ actionError === 'install'
        ? (english ? 'The update could not start. Try again or download the installer.' : '无法启动更新。你可以重试或仅下载安装包。')
        : (english ? 'The installer could not be downloaded. Try again.' : '无法下载安装包，请重试。') }}
    </NText>

    <NModal
      :show="confirmationVersion !== null"
      preset="card"
      class="league-update-confirmation"
      style="width: min(440px, calc(100vw - 32px))"
      :title="(english ? 'Update Toolbox to ' : '更新工具箱至 ') + confirmationVersion"
      :mask-closable="false"
      :close-on-esc="action !== 'installing'"
      :closable="false"
      @update:show="(show) => !show && cancelInstall()"
    >
      <p class="update-description">
        {{ english
          ? 'After the download is verified, the Toolbox will close and install the update. It will reopen when installation succeeds. League of Legends and its client will stay open. Windows may ask you to confirm.'
          : '安装包下载并验证通过后，工具箱会关闭并自动安装，安装成功后会重新打开。英雄联盟和游戏客户端会继续运行。Windows 可能会请求确认。' }}
      </p>
      <p v-if="!leagueIdle" class="update-description" role="status">
        {{ english
          ? 'Updating now interrupts Toolbox features until it reopens. Wait for the lobby if you need them this match.'
          : '现在更新会暂时中断选人小窗等功能。本局还需要这些功能时，请回到大厅后再更新。' }}
      </p>
      <NCheckbox v-model:checked="deleteInstaller" :disabled="action === 'installing'">
        {{ english ? 'Delete this installer after a successful update' : '更新成功后删除本次安装包' }}
      </NCheckbox>
      <p v-if="action === 'installing'" class="update-progress" role="status">
        {{ english ? 'Preparing the update. Keep Toolbox open until it closes on its own.'
          : '正在准备更新，请等待工具箱自动关闭。' }}
      </p>
      <template #action>
        <div class="update-confirmation-actions">
          <NButton size="small" :disabled="action === 'installing'" @click="cancelInstall">
            {{ english ? 'Cancel' : '取消' }}
          </NButton>
          <NButton
            size="small"
            type="primary"
            :loading="action === 'installing'"
            :disabled="busy"
            @click="confirmInstall"
          >
            {{ english ? 'Download and install' : '下载并安装' }}
          </NButton>
        </div>
      </template>
    </NModal>
  </div>
</template>

<script lang="ts">
import { ref } from 'vue'

type AutomaticUpdatePreferences = {
  enabled: boolean
  deleteInstaller: boolean
  attempt: { version: string; at: number } | null
}

const automaticPreferencesKey = 'hkslgt.toolbox.update.preferences'
const automaticCheckInterval = 4 * 60 * 60 * 1000
const automaticRetryDelay = 24 * 60 * 60 * 1000
const automatic = ref<AutomaticUpdatePreferences>({ enabled: false, deleteInstaller: false, attempt: null })
const preferenceError = ref(false)
const status = ref<'idle' | 'checking' | 'current' | 'available' | 'error'>('idle')
const update = ref<string | null>(null)
const action = ref<'downloading' | 'preparing' | 'installing' | null>(null)
const actionError = ref<'download' | 'install' | 'interrupted' | null>(null)
const confirmationOpen = ref(false)
const waitingForIdle = ref(false)
let idleRetry: ReturnType<typeof setTimeout> | undefined
let autoChecked = false
let preferencesLoaded = false
let automaticTimer: ReturnType<typeof setInterval> | undefined

function loadAutomaticPreferences() {
  try {
    const raw = localStorage.getItem(automaticPreferencesKey)
    if (raw === null) return
    const saved = JSON.parse(raw) as Partial<AutomaticUpdatePreferences> | null
    if (typeof saved?.enabled !== 'boolean' || typeof saved.deleteInstaller !== 'boolean') {
      throw new Error('Invalid automatic update preferences')
    }
    const attempt = saved.attempt
    automatic.value = {
      enabled: saved.enabled,
      deleteInstaller: saved.deleteInstaller,
      attempt: typeof attempt?.version === 'string' && Number.isFinite(attempt.at) ? attempt : null
    }
  } catch {
    preferenceError.value = true
  }
}

function saveAutomaticPreferences(next: AutomaticUpdatePreferences) {
  try {
    localStorage.setItem(automaticPreferencesKey, JSON.stringify(next))
    automatic.value = next
    preferenceError.value = false
    return true
  } catch {
    preferenceError.value = true
    return false
  }
}
</script>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, watch } from 'vue'
import { NButton, NCheckbox, NModal, NPopover, NSwitch, NText } from 'naive-ui'
import { useInstance } from '@renderer-shared/shards'
import { useAppCommonStore } from '@renderer-shared/shards/app-common/store'
import { AkariIpcRenderer } from '@renderer-shared/shards/ipc'
import { useLeagueClientStore } from '@renderer-shared/shards/league-client/store'
import { useSelfUpdateStore } from '@renderer-shared/shards/self-update/store'

defineProps<{ showAutomaticOptions?: boolean }>()

const app = useAppCommonStore()
const client = useLeagueClientStore()
const preferences = useSelfUpdateStore()
const ipc = useInstance(AkariIpcRenderer)
const english = computed(() => app.settings.locale.startsWith('en'))
const automaticDescription = computed(() => english.value
  ? 'Toolbox waits until League is idle, then downloads, verifies, installs and restarts. League stays open.'
  : '排队、选人、对局和结算期间暂缓更新。空闲后自动下载、验证并安装，随后重新打开工具箱。不会关闭游戏。')
const leagueIdle = computed(() => client.connectionState === 'disconnected' ||
  (client.connectionState === 'connected' && (client.gameflow.phase === 'None' || client.gameflow.phase === 'Lobby')))
const busy = computed(() => status.value === 'checking' || action.value !== null)
const manualUpdateAvailable = computed(() =>
  !automatic.value.enabled || waitingForIdle.value || automatic.value.attempt?.version === update.value ||
  actionError.value !== null || preferenceError.value
)
const confirmationVersion = ref<string | null>(null)
const deleteInstaller = ref(false)

async function check(manual = true) {
  if (busy.value || confirmationOpen.value) return null
  status.value = 'checking'
  if (manual) actionError.value = null
  try {
    const result = await ipc.call<{ availableVersion: string | null }>('league-update-main', 'check')
    update.value = result.availableVersion
    status.value = update.value ? 'available' : manual ? 'current' : 'idle'
    return update.value
  } catch {
    update.value = null
    status.value = manual ? 'error' : 'idle'
    return null
  }
}

async function openDownload() {
  const version = update.value
  if (!version || busy.value || confirmationOpen.value || !manualUpdateAvailable.value) return
  action.value = 'downloading'
  actionError.value = null
  try {
    await ipc.call('league-update-main', 'openDownload', version)
  } catch {
    actionError.value = 'download'
  } finally {
    action.value = null
  }
}

function openInstallConfirmation() {
  if (!update.value || busy.value || confirmationOpen.value || !manualUpdateAvailable.value) return
  actionError.value = null
  deleteInstaller.value = false
  confirmationVersion.value = update.value
  confirmationOpen.value = true
}

function cancelInstall() {
  if (confirmationVersion.value && action.value !== 'installing') {
    confirmationVersion.value = null
    confirmationOpen.value = false
  }
}

async function confirmInstall() {
  const version = confirmationVersion.value
  if (!version || busy.value) return
  if (version !== update.value) {
    cancelInstall()
    return
  }

  await install(version, deleteInstaller.value)
}

async function install(version: string, removeInstaller: boolean, background = false) {
  clearIdleWait()
  action.value = 'installing'
  actionError.value = null
  try {
    if (background) {
      const result = await ipc.call<{ deferred?: boolean; interrupted?: boolean } | null>(
        'league-update-main', 'installAutomaticUpdate', version, removeInstaller
      )
      if (result?.deferred) {
        action.value = null
        waitForIdle()
      } else if (result?.interrupted) {
        // The installer is already waiting for exit. Keep the recorded attempt.
        action.value = null
        actionError.value = 'interrupted'
      }
    } else {
      await ipc.call('league-update-main', 'installUpdate', version, removeInstaller)
    }
    // Installation was handed off. Keep the actions disabled while the Toolbox exits.
  } catch {
    actionError.value = 'install'
    action.value = null
    cancelInstall()
  }
}

function clearIdleWait() {
  waitingForIdle.value = false
  clearTimeout(idleRetry)
  idleRetry = undefined
}

function waitForIdle() {
  // Deferring is not a failed installation. Preserve the retry limit for genuine failures.
  if (automatic.value.attempt && !saveAutomaticPreferences({ ...automatic.value, attempt: null })) return
  waitingForIdle.value = true
  // The native check can see a starting, disconnected or second client before Vue can.
  // If the UI already looks idle there might be no further phase event.
  if (leagueIdle.value) idleRetry = setTimeout(resumeWhenIdle, 5 * 60 * 1000)
}

function resumeWhenIdle() {
  if (waitingForIdle.value && leagueIdle.value) void runAutomaticCheck()
}

watch(leagueIdle, resumeWhenIdle)

async function runAutomaticCheck(manual = false) {
  if (!automatic.value.enabled || busy.value || confirmationOpen.value) return
  clearIdleWait()
  const version = await check(manual)
  if (!version || !automatic.value.enabled || busy.value || confirmationOpen.value) return

  const now = Date.now()
  const { attempt } = automatic.value
  if (attempt?.version === version && Math.abs(now - attempt.at) < automaticRetryDelay) return
  if (!leagueIdle.value) return waitForIdle()
  // Persist before handing off so a failed install that reopens this version cannot trigger a loop.
  if (!saveAutomaticPreferences({ ...automatic.value, attempt: { version, at: now } })) return
  action.value = 'preparing'
  actionError.value = null
  try {
    await ipc.call('league-update-main', 'prepareUpdate', version)
  } catch {
    actionError.value = 'download'
    return
  } finally {
    action.value = null
  }
  if (!automatic.value.enabled) return
  if (!leagueIdle.value) return waitForIdle()
  await install(version, automatic.value.deleteInstaller, true)
}

function startAutomaticChecks() {
  if (automaticTimer !== undefined) return
  automaticTimer = setInterval(runAutomaticCheck, automaticCheckInterval)
  void runAutomaticCheck()
}

function setAutomaticEnabled(enabled: boolean) {
  if (enabled === automatic.value.enabled || action.value === 'installing' || (enabled && busy.value)) return
  if (!saveAutomaticPreferences({ ...automatic.value, enabled, attempt: null })) return
  if (enabled) {
    startAutomaticChecks()
  } else {
    clearIdleWait()
    clearInterval(automaticTimer)
    automaticTimer = undefined
  }
}

function setAutomaticCleanup(deleteInstaller: boolean) {
  if (action.value !== 'installing') saveAutomaticPreferences({ ...automatic.value, deleteInstaller })
}

onMounted(() => {
  if (!preferencesLoaded) {
    preferencesLoaded = true
    loadAutomaticPreferences()
  }
  if (automatic.value.enabled) {
    startAutomaticChecks()
    return
  }
  if (!autoChecked && preferences.settings.autoCheckUpdates) {
    autoChecked = true
    void check(false)
  }
})
onBeforeUnmount(cancelInstall)
</script>

<style scoped>
.league-update {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  min-width: 0;
  font-size: 12px;
}
.update-version { overflow-wrap: anywhere; }
.automatic-update {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 12px;
}
.automatic-update-label { flex: 1; padding-block: 6px; }
.automatic-update-label strong { font-weight: 630; }
.automatic-update-label p { margin: 3px 0 0; color: var(--hk-muted); font-size: 12px; }
.automatic-update-heading { display: flex; align-items: center; gap: 8px; }
.update-options {
  display: inline-flex; gap: 2px; align-items: center; padding: 1px 3px;
  color: var(--hk-action); background: transparent; cursor: pointer;
  border: none; border-radius: 6px; font-size: 12px;
}
.update-options:hover { background: var(--hk-tint); }
.league-update :deep(.n-button.update-primary) { color: var(--n-text-color); }
.update-error { flex-basis: 100%; }
.update-description { margin: 0 0 12px; line-height: 1.6; }
.update-progress { margin: 12px 0 0; }
.update-confirmation-actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; }
</style>
