<template>
  <NScrollbar>
    <main class="league-overview">
      <h1>{{ english ? 'Overview' : '总览' }}</h1>
      <section class="overview-panel client-launchers" aria-labelledby="league-launchers">
        <div class="client-panel" aria-live="polite">
          <div class="game-badge">
            <img class="league-game-mark" :src="leagueLogo" alt="" />
            <span :class="{ online: client.isConnected, connecting: client.isConnecting }"></span>
          </div>
          <div>
            <h2 id="league-launchers">{{ clientStatus }}</h2>
            <p>{{ phase }}</p>
          </div>
        </div>
        <div v-if="launchers.length" class="launcher-list" role="group"
          :aria-label="english ? 'Launch League' : '启动英雄联盟'">
          <button v-for="launcher in launchers" :key="launcher.id" type="button"
            :data-client-launcher="launcher.id" class="launcher-button"
            :disabled="launching !== null" :aria-busy="launching === launcher.id"
            @click="launchClient(launcher)">
            <img :src="launcher.icon" alt="" />
            <span class="launcher-name">
              <strong>{{ launching === launcher.id ? (english ? 'Launching…' : '正在启动…') : launcher.name }}</strong>
              <span class="launcher-path" :title="launcher.path">{{ launcher.path }}</span>
            </span>
          </button>
        </div>
        <p v-else-if="!client.isConnected" class="missing-client">{{ english ? 'No supported League client installation was found.' : '未找到可启动的英雄联盟客户端。' }}</p>
      </section>

      <div class="overview-columns">
        <section>
          <h2>{{ english ? 'Quick settings' : '常用功能' }}</h2>
          <div class="overview-panel">
          <div class="quick-row" v-for="setting in quickSettings" :key="setting.id">
            <div><strong>{{ setting.label }}</strong><p :id="'quick-' + setting.id">{{ setting.description }}</p></div>
            <NSwitch :aria-label="setting.label" :aria-describedby="'quick-' + setting.id"
              :value="setting.value" :loading="saving[setting.id]"
              @update:value="(value) => changeSetting(setting, value)" />
          </div>
          </div>
        </section>

        <section>
          <h2>RESG</h2>
          <div class="overview-panel resg-panel">
            <strong>{{ english ? 'Hextech ARAM' : '海克斯大乱斗' }}</strong>
            <p>{{ english ? 'View builds and augments for the current champion.' : '跟随当前英雄，查看出装与强化。' }}</p>
            <div class="resg-actions">
              <ResgWindowButton overview />
              <NButton size="small" @click="openSettingsModal('multi-window')">
                {{ english ? 'Window settings' : '窗口设置' }}
              </NButton>
            </div>
          </div>
        </section>
      </div>

      <button type="button" class="overview-panel lookup-row" @click="router.push({ name: 'league-lookup' })">
        <svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2">
          <circle cx="10" cy="10" r="7"/><path d="m15 15 6 6" stroke-linecap="round"/>
        </svg>
        {{ english ? 'Player lookup' : '玩家查询' }}
      </button>

      <footer>
        <NButton size="small" text @click="openSettingsModal('about')">{{ english ? 'About the Toolbox' : '关于工具箱' }}</NButton>
        <LeagueUpdateButton />
      </footer>
    </main>
  </NScrollbar>
</template>

<script setup lang="ts">
import leagueLogo from '@renderer-shared/assets/ico/league.ico?url'
import riotLogo from '@renderer-shared/assets/ico/riotclient.ico?url'
import weGameLogo from '@renderer-shared/assets/ico/wegame.ico?url'
import { useInstance } from '@renderer-shared/shards'
import { useAppCommonStore } from '@renderer-shared/shards/app-common/store'
import { AutoGameflowRenderer } from '@renderer-shared/shards/auto-gameflow'
import { useAutoGameflowStore } from '@renderer-shared/shards/auto-gameflow/store'
import { ClientInstallationRenderer } from '@renderer-shared/shards/client-installation'
import { useClientInstallationStore } from '@renderer-shared/shards/client-installation/store'
import { useLeagueClientStore } from '@renderer-shared/shards/league-client/store'
import { WindowManagerRenderer } from '@renderer-shared/shards/window-manager'
import { useAuxWindowStore } from '@renderer-shared/shards/window-manager/store'
import { NButton, NScrollbar, NSwitch, useMessage } from 'naive-ui'
import { computed, reactive, ref } from 'vue'
import { useRouter } from 'vue-router'

import ResgWindowButton from '@main-window/components/resg-window/ResgWindowButton.vue'
import { useMainWindowAppContext } from '@main-window/context'
import LeagueUpdateButton from './LeagueUpdateButton.vue'

const client = useLeagueClientStore()
const installations = useClientInstallationStore()
const clientInstallation = useInstance(ClientInstallationRenderer)
const app = useAppCommonStore()
const autoGameflow = useAutoGameflowStore()
const aux = useAuxWindowStore()
const autoGameflowRenderer = useInstance(AutoGameflowRenderer)
const windows = useInstance(WindowManagerRenderer)
const router = useRouter()
const message = useMessage()
const { openSettingsModal } = useMainWindowAppContext()
const english = computed(() => app.settings.locale.startsWith('en'))

type Launcher = {
  id: string
  name: string
  icon: string
  path: string | null
  start: () => Promise<unknown>
}

const launching = ref<string | null>(null)
const launchers = computed(() => {
  const options: Launcher[] = [
    {
      id: 'tcls', name: english.value ? 'TCLS client' : 'TCLS 客户端', icon: leagueLogo,
      path: installations.tclsExecutablePath,
      start: () => clientInstallation.launchTencentTcls()
    },
    {
      id: 'wegame', name: 'WeGame', icon: weGameLogo,
      path: installations.weGameLauncherExecutablePath ?? installations.weGameExecutablePath,
      start: () => installations.weGameLauncherExecutablePath
        ? clientInstallation.launchWeGameLeagueOfLegends()
        : clientInstallation.launchWeGame()
    },
    {
      id: 'riot', name: 'Riot Client', icon: riotLogo,
      path: installations.officialRiotClientExecutablePath,
      start: () => clientInstallation.launchDefaultRiotClient()
    }
  ]
  return options.filter((option): option is Launcher & { path: string } => Boolean(option.path?.trim()))
})

async function launchClient(launcher: Launcher) {
  if (launching.value) return
  launching.value = launcher.id
  try {
    await launcher.start()
  } catch {
    message.error(english.value ? `Could not launch ${launcher.name}. Check the installation and try again.` : `无法启动 ${launcher.name}。请检查安装后重试。`)
  } finally {
    launching.value = null
  }
}

const clientStatus = computed(() => {
  if (client.isConnected) return english.value ? 'League client connected' : '英雄联盟客户端已连接'
  if (client.isConnecting) return english.value ? 'Connecting to League' : '正在连接英雄联盟'
  return english.value ? 'League client disconnected' : '英雄联盟客户端未连接'
})

const phase = computed(() => {
  if (!client.isConnected) return english.value ? 'Start and sign in to the League client.' : '启动英雄联盟客户端并登录。'
  switch (client.gameflow.phase) {
    case 'Lobby': return english.value ? 'In lobby' : '当前在大厅'
    case 'Matchmaking': return english.value ? 'Finding match' : '正在匹配'
    case 'ReadyCheck': return english.value ? 'Match found' : '对局确认中'
    case 'ChampSelect': return english.value ? 'Champion select' : '选人阶段'
    case 'GameStart': return english.value ? 'Starting match' : '正在进入对局'
    case 'InProgress': return english.value ? 'In a match' : '对局进行中'
    case 'Reconnect': return english.value ? 'Reconnect available' : '可重新连接对局'
    case 'WatchInProgress': return english.value ? 'Spectating' : '正在观战'
    case 'WaitingForStats': return english.value ? 'Waiting for results' : '正在等待战绩'
    case 'PreEndOfGame':
    case 'EndOfGame': return english.value ? 'Post-game' : '对局结算中'
    case 'TerminatedInError': return english.value ? 'Match interrupted' : '对局异常中止'
    default: return english.value ? 'Ready to use' : '工具箱可用'
  }
})

const quickSettings = computed(() => [
  {
    id: 'accept', label: english.value ? 'Auto-accept matches' : '自动接受对局',
    description: english.value ? 'Confirm when a match is found.' : '找到对局后自动确认。',
    value: autoGameflow.settings.autoAcceptEnabled,
    apply: (value: boolean) => autoGameflowRenderer.setAutoAcceptEnabled(value)
  },
  {
    id: 'aux', label: english.value ? 'Compact companion window' : '小型辅助面板',
    description: english.value ? 'Show ARAM lobby and champion select status.' : '显示大乱斗房间和选人状态。',
    value: aux.settings.enabled,
    apply: (value: boolean) => windows.auxWindow.setEnabled(value)
  }
])

const saving = reactive<Record<string, boolean>>({})
async function changeSetting(setting: (typeof quickSettings.value)[number], value: boolean) {
  if (saving[setting.id]) return
  saving[setting.id] = true
  try {
    await setting.apply(value)
  } catch {
    message.error(english.value ? 'Setting could not be saved.' : '设置未能保存。')
  } finally {
    saving[setting.id] = false
  }
}

</script>

<style scoped>
.league-overview {
  max-width: var(--hk-width);
  box-sizing: border-box;
  margin: 0 auto;
  padding: 20px var(--hk-gutter) 28px;
  color: var(--hk-ink);
  font-size: 14px;
  line-height: 1.45;
}
h1 { margin: 0 0 20px; font-size: 30px; line-height: 1.2; letter-spacing: -.02em; font-weight: 700; }
h2 { margin: 0 0 8px 16px; font-size: 14px; color: var(--hk-secondary); font-weight: 550; }
strong { font-weight: 600; font-size: 15px; }
p { margin: 3px 0 0; color: var(--hk-secondary); font-size: 13px; }
.overview-panel { border-radius: var(--hk-corner); background: var(--hk-surface); padding: 0 18px; }
.client-panel, .launcher-button, .quick-row, .lookup-row, .resg-actions, footer {
  display: flex; align-items: center; gap: 12px;
}
.client-panel { gap: 16px; padding: 18px 0; }
.client-panel h2 { color: inherit; font-size: 17px; font-weight: 650; margin: 0; }
.game-badge {
  position: relative;
  padding: 7px;
  border-radius: 13px;
  background: #122230;
  flex: none;
}
.league-game-mark { width: 32px; height: 32px; object-fit: contain; display: block; }
.game-badge span {
  position: absolute; right: -3px; bottom: -3px;
  border: 3px solid var(--hk-surface); border-radius: 50%;
  width: 15px; height: 15px; box-sizing: border-box; background: #8e8e93;
}
.game-badge .connecting { background: #ff9f0a; }
.game-badge .online { background: var(--hk-positive); }
.launcher-list { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 205px), 1fr)); gap: 12px; }
.launcher-list, .missing-client, .quick-row + .quick-row { border-top: 1px solid var(--hk-line); }
.launcher-list, .missing-client { margin: 0; padding: 12px 0; }
.launcher-button, .lookup-row {
  cursor: pointer; font: inherit; color: inherit; text-align: left;
  border: 0; min-width: 0; transition: background-color 120ms ease-out;
}
.launcher-button { padding: 8px 12px; border-radius: 12px; background: var(--hk-canvas); }
.launcher-button img { width: 26px; height: 26px; object-fit: contain; flex: none; }
.launcher-name { flex: 1; min-width: 0; }
.launcher-name strong { font-size: 14px; }
.launcher-path { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12px; color: var(--hk-secondary); }
.launcher-button::after, .lookup-row::after {
  content: ''; display: block; width: 7px; height: 7px; flex: none; margin-left: auto;
  border: solid var(--hk-secondary); border-width: 1.6px 1.6px 0 0; transform: rotate(45deg);
}
.launcher-button::after { border-color: var(--hk-action); }
.launcher-button:disabled { opacity: .65; cursor: wait; }
.overview-columns { display: grid; grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr); gap: 18px; margin: 22px 0 18px; }
.overview-columns section { display: flex; flex-direction: column; }
.overview-columns .overview-panel { flex: 1; }
.quick-row { justify-content: space-between; padding: 15px 0; }
.resg-panel { display: flex; flex-direction: column; padding-block: 16px; }
.resg-actions { margin-top: auto; padding-top: 14px; flex-wrap: wrap; }
.lookup-row { width: 100%; min-height: 52px; color: var(--hk-action); font-weight: 600; }
.launcher-button:hover:enabled, .lookup-row:hover { background: color-mix(in srgb, var(--hk-surface) 90%, var(--hk-action)); }
.launcher-button:active:enabled, .lookup-row:active { background: color-mix(in srgb, var(--hk-surface) 82%, var(--hk-action)); }
footer { justify-content: space-between; flex-wrap: wrap; margin: 18px 6px 0; color: var(--hk-secondary); }
@media (max-width: 800px) { .overview-columns { grid-template-columns: 1fr; } }
@media (prefers-reduced-motion: reduce) { .launcher-button, .lookup-row { transition: none; } }
</style>
