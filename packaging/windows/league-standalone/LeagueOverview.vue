<template>
  <NScrollbar>
    <main class="league-overview" :data-scene="scene.id" :class="{ 'reduce-glass': reduce }">
      <header>
        <h1>{{ english ? 'Overview' : '总览' }}</h1>
        <button class="pill lookup-row" @click="router.push({ name: 'league-lookup' })">
          <Glyph name="search" />{{ english ? 'Search players' : '搜索玩家' }}
        </button>
        <button class="pill round" :aria-label="english ? 'Switch theme' : '切换深浅色'"
          @click="appearance.setTheme(app.colorTheme === 'dark' ? 'light' : 'dark')">
          <Glyph :name="app.colorTheme === 'dark' ? 'sun' : 'moon'" />
        </button>
        <button class="pill round" :aria-label="english ? 'Open Mini' : '打开小窗'" @click="windows.auxWindow.show()">
          <Glyph name="mini" />
        </button>
      </header>

      <section class="hero" aria-labelledby="mode-title">
        <div class="client-status" aria-live="polite">
          <i :class="{ online: client.isConnected, connecting: client.isConnecting }"></i>
          {{ clientStatus }}<span v-if="client.isConnected">· &nbsp;{{ phase }}</span>
        </div>
        <h2 id="mode-title">{{ modeTitle }}</h2>
        <div v-if="lineup.length" class="lineup" :aria-label="english ? 'Team' : '我方阵容'">
          <div v-for="member in lineup" :key="member.cellId" :class="{ own: member.isLocal }"
            :title="member.championId ? client.gameData.championName(member.championId) : phase">
            <img v-if="member.championId" :src="LeagueClientRenderer.url(championIconUri(member.championId))"
              :alt="client.gameData.championName(member.championId)" />
            <Glyph v-else name="more" />
          </div>
        </div>
        <div v-else-if="!client.isConnected && !launchers.length" class="missing-client">
          {{ english ? 'Start League and sign in to connect.' : '启动英雄联盟客户端并登录后自动连接。' }}
        </div>
        <div class="hero-actions">
          <button class="pill primary" @click="windows.auxWindow.show()">
            <Glyph name="mini" />{{ english ? 'Open Mini' : '选人小窗' }}
          </button>
          <NPopover trigger="click" placement="bottom-start">
            <template #trigger>
              <button class="pill"><Glyph name="book" />{{ english ? 'Builds' : '出装推荐' }}<Glyph name="down" /></button>
            </template>
            <div class="popover-tools">
              <ResgWindowButton overview />
              <NButton size="small" @click="openSettingsModal('multi-window')">{{ english ? 'Window settings' : '窗口设置' }}</NButton>
            </div>
          </NPopover>
        </div>
        <NPopover trigger="click" placement="bottom-end">
          <template #trigger>
            <button class="pill artwork"><Glyph name="photo" />{{ english ? scene.en : scene.zh }}</button>
          </template>
          <div class="art-choices">
            <button v-for="art in scenes" :key="art.id" :aria-pressed="scene.id === art.id" @click="chooseScene(art.id)">
              {{ english ? art.en : art.zh }} <Glyph v-if="scene.id === art.id" name="ok" />
            </button>
            <label>{{ english ? 'Reduce transparency' : '降低透明度' }}
              <NSwitch size="small" :value="reduce" @update:value="setReduce" />
            </label>
          </div>
        </NPopover>
      </section>

      <div class="overview-columns">
        <section class="overview-panel">
          <div class="panel-head">
            <h2>{{ english ? 'Quick settings' : '常用功能' }}</h2>
            <button @click="router.push({ name: 'automation' })">{{ english ? 'Manage' : '管理' }}<Glyph name="right" /></button>
          </div>
          <div class="quick-row" v-for="setting in quickSettings" :key="setting.id">
            <span class="tile" :class="setting.id"><Glyph :name="setting.icon" /></span>
            <div class="setting-text"><strong>{{ setting.label }}</strong><p :id="'quick-' + setting.id">{{ setting.description }}</p></div>
            <NSwitch :aria-label="setting.label" :aria-describedby="'quick-' + setting.id"
              :value="setting.value" :loading="saving[setting.id]"
              @update:value="(value) => changeSetting(setting, value)" />
          </div>
        </section>
        <section class="overview-panel">
          <div class="panel-head">
            <h2>{{ english ? 'Recent matches' : '最近战绩' }}</h2>
            <button @click="openHistory">{{ english ? 'See all' : '查看全部' }}<Glyph name="right" /></button>
          </div>
          <LeagueRecentMatches :english="english" @open="openHistory" />
        </section>
      </div>
      <footer>
        <button @click="openSettingsModal('about')"><Glyph name="info" />{{ english ? 'About' : '关于工具箱' }}</button>
        <div v-if="launchers.length" class="launcher-list" role="group" :aria-label="english ? 'Launch League' : '启动英雄联盟'">
          <button v-for="launcher in launchers" :key="launcher.id" type="button"
            :data-client-launcher="launcher.id" class="launcher-button" :title="launcher.path"
            :disabled="launching !== null" :aria-busy="launching === launcher.id" @click="launchClient(launcher)">
            <img :src="launcher.icon" alt="" />
            {{ launching === launcher.id ? (english ? 'Launching…' : '正在启动…') : launcher.name }}
          </button>
        </div>
        <LeagueUpdateButton />
      </footer>
    </main>
  </NScrollbar>
</template>

<script lang="ts">
import { shallowReactive } from 'vue'
import type { AuxView } from 'virtual:mgs-league-mini-activity'

// The IPC subscriber is scoped to the lifetime of the main webview, not to each route visit.
const activity = shallowReactive<{ view: AuxView | null }>({ view: null })
let subscribed = false
</script>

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

import { AppCommonRenderer } from '@renderer-shared/shards/app-common'
import { LeagueClientRenderer } from '@renderer-shared/shards/league-client'
import { championIconUri } from '@renderer-shared/shards/league-client/game-data-assets'
import { PiniaMobxUtilsRenderer } from '@renderer-shared/shards/pinia-mobx-utils'
import { NPopover } from 'naive-ui'
import { h } from 'vue'
import LeagueRecentMatches from './LeagueRecentMatches.vue'

const glyphs = {
  "search": "M16.9 16.9 21 21M18.5 10.8a7.7 7.7 0 1 1-15.4 0 7.7 7.7 0 1 1 15.4 0",
  "mini": "M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2ZM11 11h7v6h-7z",
  "down": "m6 9 6 6 6-6",
  "right": "m9 5 7 7-7 7",
  "sun": "M17 12a5 5 0 1 1-10 0 5 5 0 1 1 10 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5",
  "moon": "M21 14a9.2 9.2 0 0 1-17-7 9 9 0 0 1 7-4 8 8 0 0 0 10 11Z",
  "ok": "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0ZM8 12l3 3 5-6",
  "heart": "M12 21 4 13C-2 6 7 0 12 7c5-7 14-1 8 6Z",
  "back": "M4 10h11q5 0 5 5t-5 5h-4M9 4l-6 6 6 6",
  "more": "M4 12h.5M12 12h.5M20 12h.5",
  "photo": "M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM3 17l6-6 4 4 2-2 6 5M17 9a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0",
  "book": "M12 6Q8 3 2 5v14q6-2 10 1 4-3 10-1V5q-6-2-10 1Zm0 0v14",
  "info": "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM12 11v5m0-9v.3"
}
const Glyph = ({ name }: { name: string }) => h('svg', {
  width: 20, height: 20, viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor',
  'stroke-width': 1.8, 'stroke-linecap': 'round', 'stroke-linejoin': 'round', 'aria-hidden': true
}, [h('path', { d: glyphs[name as keyof typeof glyphs] })])

const appearance = useInstance(AppCommonRenderer)
const sync = useInstance(PiniaMobxUtilsRenderer)
if (!subscribed) {
  subscribed = true
  sync.sync('aux-activity-main', 'state', activity).catch(() =>
    message.warning(english.value ? 'Team preview unavailable.' : '暂时无法读取阵容。'))
}
const lineup = computed(() => {
  if (!client.isConnected || activity.view?.phase !== 'ChampSelect') return []
  return [...(activity.view.team ?? [])].sort((a, b) => Number(b.isLocal) - Number(a.isLocal))
})
const modeTitle = computed(() => {
  if (client.isConnected && activity.view?.gameMode === 'ARAM') return english.value ? 'ARAM' : '极地大乱斗'
  return english.value ? 'ARAM Mayhem' : '海克斯大乱斗'
})
const openHistory = () => router.push({ name: 'player-tabs' })
const scenes = [
  { id: 'kindred', zh: '灵魂莲华 · 千珏', en: 'Spirit Blossom Kindred' },
  { id: 'ahri', zh: '灵魂莲华 · 阿狸', en: 'Spirit Blossom Ahri' },
  { id: 'aurora', zh: '双界灵兔 · 阿萝拉', en: 'Aurora' }
]
const choice = ref<string | null>(null)
const reduce = ref(false)
try {
  choice.value = localStorage.getItem('hkslgt.overview.scene')
  reduce.value = localStorage.getItem('hkslgt.overview.reduce') === 'true'
} catch {
  // A read-only profile still supports in-memory preferences.
}
const scene = computed(() => scenes.find(s => s.id === choice.value) ??
  scenes[app.colorTheme === 'dark' ? 0 : 1])
function saveAppearance(key: string, value: string) {
  try { localStorage.setItem('hkslgt.overview.' + key, value) }
  catch { message.warning(english.value ? 'Applied for this session only.' : '本次生效，未能保存外观。') }
}
function chooseScene(id: string) {
  choice.value = id
  saveAppearance('scene', id)
}
function setReduce(value: boolean) {
  reduce.value = value
  saveAppearance('reduce', String(value))
}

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
    id: 'accept', icon: 'ok', label: english.value ? 'Auto-accept matches' : '自动接受对局',
    description: english.value ? 'Confirm when a match is found.' : '找到对局后自动确认',
    value: autoGameflow.settings.autoAcceptEnabled,
    apply: (value: boolean) => autoGameflowRenderer.setAutoAcceptEnabled(value)
  },
  {
    id: 'aux', icon: 'mini', label: english.value ? 'Compact companion window' : '小型辅助面板',
    description: english.value ? 'Show ARAM lobby and champion select status.' : '进房和选人时自动打开',
    value: aux.settings.enabled,
    apply: (value: boolean) => windows.auxWindow.setEnabled(value)
  },
  {
    id: 'honor', icon: 'heart', label: english.value ? 'Auto-honor' : '自动点赞',
    description: english.value ? 'Honor players after each match.' : '对局结束后为队友点赞',
    value: autoGameflow.settings.autoHonorEnabled,
    apply: (value: boolean) => autoGameflowRenderer.setAutoHonorEnabled(value)
  },
  {
    id: 'return', icon: 'back', label: english.value ? 'Return to lobby' : '返回房间',
    description: english.value ? 'Rejoin the lobby after results.' : '结算后自动回到房间',
    value: autoGameflow.settings.playAgainEnabled,
    apply: (value: boolean) => autoGameflowRenderer.setPlayAgainEnabled(value)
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
  margin: 0 auto;
  width: min(100%, 1360px);
  box-sizing: border-box;
  padding: 0 clamp(20px, 3.35vw, 56px) 12px;
  color: var(--hk-ink);
  font-size: 14px;
  line-height: 1.45;
  --hk-row: clamp(56px, 8.2vh, 84px);
}
h1,h2,p { margin: 0; }
header, .hero-actions, .client-status, .popover-tools, .lineup, .quick-row, .panel-head, footer, .launcher-list {
  display: flex; align-items: center; gap: 12px;
}
header { min-height: 52px; gap: 10px; }
h1 { margin-right: auto; font-size: 25px; font-weight: 720; letter-spacing: -.02em; }
.league-overview button, .art-choices button {
  font: inherit; color: inherit; display: inline-flex; align-items: center; justify-content: center;
  cursor: pointer; background: none; gap: 8px; border: 0; padding: 4px; border-radius: 10px;
}
button:disabled { opacity: .6; cursor: wait; }
button.pill {
  min-height: 43px; padding-inline: 19px; border-radius: 100px; font-weight: 600;
  background: linear-gradient(135deg,#ffffff14,transparent 50%,#abcaff16),var(--hk-veil);
  box-shadow: inset 1px 1px 1px #fff2, 0 6px 16px #05112f13;
  border: 1px solid var(--hk-edge); backdrop-filter: blur(16px) saturate(1.3);
  transition: background-color .15s, transform .15s;
}
button.pill:hover { background-color: var(--hk-surface); }
button.pill:active { transform: scale(.97); }
button.round { width: 43px; padding: 0; }
button.lookup-row { justify-content: flex-start; width: clamp(155px,15vw,205px); font-size: 13px; }
.hero {
  position: relative; min-height: clamp(226px, calc(50.5vh - 90px), 520px); display: flex;
  flex-direction: column; align-items: flex-start; justify-content: center; gap: 16px;
  padding: 14px 0 25px; box-sizing: border-box;
}
.client-status,.missing-client { color: var(--hk-muted); font-size: 13px; font-weight: 540; gap: 9px; }
.client-status i { height: 8px; width: 8px; background: currentColor; border-radius: 50%; }
.client-status .online { background: #25e887; box-shadow: 0 0 14px #25e88785; }
.client-status .connecting { background: #ffb13b; }
.hero h2 { font-size: clamp(36px,3.9vw,62px); line-height: 1.15; letter-spacing: -.045em; font-weight: 760; }
.lineup { gap: 9px; }
.lineup div {
  width: 39px; height: 39px; display: grid; place-items: center; overflow: hidden;
  border-radius: 50%; border: 1px solid #fff5; background: #13223f66; box-shadow: 0 3px 11px #07122b50;
}
.lineup img { width: 100%; height: 100%; object-fit: cover; }
.lineup .own { outline: 2px solid #ffd877; outline-offset: 1px; }
.hero-actions { margin-top: 12px; }
button.primary { background: linear-gradient(150deg,#fff,#cad8ed); color: #10213b; border-color: #fffd; }
:global([data-theme='light'] .league-overview button.primary) { background: linear-gradient(150deg,#2169da,#0550ad); color: white; }
button.primary:hover { filter: brightness(1.08); }
button.artwork {
  position: absolute; bottom: 20px; right: 0; font-size: 12px; min-height: 32px; padding: 5px 12px;
}
button.artwork :deep(svg),footer :deep(svg),.hero-actions button :deep(svg:nth-last-child(1):not(:first-child)) { width: 15px; }
.art-choices { min-width: 174px; display: grid; gap: 4px; }
.art-choices :is(button,label) { display: flex; justify-content: space-between; align-items: center; padding: 8px; }
.art-choices button:hover { background: #8395b529; }
.overview-columns { display: grid; gap: clamp(15px,1.65vw,26px); grid-template-columns: minmax(320px,4fr) minmax(360px,5fr); }
.overview-panel {
  border: 1px solid var(--hk-line); border-top-color: var(--hk-edge); border-radius: 26px;
  background: linear-gradient(133deg,#ffffff09,transparent 45%,#a5bdf907),var(--hk-shelf);
  padding: 15px clamp(16px,1.8vw,28px) 10px; backdrop-filter: blur(20px) saturate(1.25);
  box-shadow: inset 0 1px 1px #ffffff09,0 9px 30px #0a102014;
}
.panel-head { justify-content: space-between; margin-bottom: 8px; min-height: 32px; }
.panel-head h2 { font-size: 20px; font-weight: 680; }
.panel-head button { gap: 1px; font-size: 13px; color: var(--hk-action); }
.panel-head button :deep(svg) { width: 14px; }
.panel-head button:hover, footer button:hover { background: var(--hk-tint); }
.quick-row { min-height: var(--hk-row); position: relative; }
.quick-row + .quick-row::before { content: ''; position: absolute; top: 0; left: 48px; right: 0; height: 1px; background: var(--hk-line); }
.tile { display: grid; place-items: center; width: 36px; height: 36px; border-radius: 11px; flex: none; color: white; box-shadow: inset 0 1px 1px #fffa; }
.accept { background: linear-gradient(#49b6ff,#0572ff); }
.aux { background: linear-gradient(#bb99ff,#7748ed); }
.honor { background: linear-gradient(#ff8ca6,#fa2a57); }
.return { background: linear-gradient(#58dea4,#02b678); }
.setting-text { flex: 1; padding-block: 6px; }
.setting-text strong { font-weight: 630; }
.setting-text p { margin-top: 3px; color: var(--hk-muted); font-size: 12px; }
.quick-row :deep(.n-switch__rail) { min-width: 44px; height: 26px; border-radius: 20px; }
.quick-row :deep(.n-switch__button) { width: 22px; height: 22px; border-radius: 50%; }
footer { min-height: 43px; font-size: 13px; color: var(--hk-muted); flex-wrap: wrap; gap: 8px; }
footer > button { margin-right: auto; }
.launcher-list { flex-wrap: wrap; }
.launcher-button img { width: 16px; height: 16px; }
footer :deep(.n-button) { color: inherit; }
footer :deep(.league-update) { flex-wrap: wrap; }
@media (max-height: 700px) {
  .hero { min-height: 208px; padding-block: 10px 15px; gap: 10px; }
  .hero-actions { margin-top: 6px; }
  .overview-panel { padding-block: 10px 4px; }
}
@media (max-width: 965px) {
  .overview-columns { grid-template-columns: minmax(0, 1fr); }
  .hero { padding-bottom: 46px; }
  button.artwork { bottom: 8px; }
}
@media (max-width: 810px) {
  button.lookup-row { width: auto; }
  header { flex-wrap: wrap; }
  .hero-actions { gap: 6px; flex-wrap: wrap; }
  button.pill:not(.round) { padding-inline: 12px; }
}
@media (prefers-reduced-motion: reduce) {
  button.pill { transition: none; }
  button.pill:active { transform: none; }
}
</style>
