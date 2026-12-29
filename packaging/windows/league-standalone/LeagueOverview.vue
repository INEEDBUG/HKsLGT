<template>
  <NScrollbar>
    <main class="league-overview">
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
          {{ clientStatus }}<span v-if="client.isConnected">{{ phase }}</span>
        </div>
        <h2 id="mode-title">{{ modeTitle }}</h2>
        <div v-if="lineup.length" class="lineup" :aria-label="english ? 'Team' : '我方阵容'">
          <span aria-hidden="true">{{ english ? 'Team' : '我方阵容' }}</span>
          <div v-for="member in lineup" :key="member.cellId" :class="{ own: member.isLocal }"
            :title="member.championId ? client.gameData.championName(member.championId) : phase">
            <template v-if="member.championId">
              <span aria-hidden="true">{{ client.gameData.champions[member.championId]?.name?.slice(0, 2) || member.championId }}</span>
              <LcuImage :src="championIconUri(member.championId)" :alt="client.gameData.championName(member.championId)" />
            </template>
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
        <LeagueArtwork :theme="app.colorTheme" :english="english">
          <Glyph name="photo" />
        </LeagueArtwork>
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
          <LeagueRecentMatches :english="english">
            <template #header="{ options, current, changeMode }">
              <div class="panel-head match-head">
                <h2>{{ english ? 'Recent matches' : '最近战绩' }}</h2>
                <NDropdown v-if="options[0].count || current.key !== 'all'" trigger="click" placement="bottom-start"
                  :value="current.key" :options="options" @select="changeMode">
                  <button type="button" class="match-filter" aria-haspopup="menu"
                    :aria-label="(english ? 'Filter last 20 games, ' : '筛选最近 20 场，') + current.label"
                    :title="english ? 'Verified games in the last 20 · Showing up to 4' : '最近 20 场中可确认的场数，最多展示 4 场'">
                    {{ current.short }}<Glyph name="down" />
                  </button>
                </NDropdown>
                <button class="all-history" @click="openHistory">{{ english ? 'See all' : '查看全部' }}<Glyph name="right" /></button>
              </div>
            </template>
          </LeagueRecentMatches>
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
import { NButton, NDropdown, NScrollbar, NSwitch, useMessage } from 'naive-ui'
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
import LcuImage from '@renderer-shared/components/LcuImage.vue'
import { championIconUri } from '@renderer-shared/shards/league-client/game-data-assets'
import { PiniaMobxUtilsRenderer } from '@renderer-shared/shards/pinia-mobx-utils'
import { NPopover } from 'naive-ui'
import { h } from 'vue'
import LeagueRecentMatches from './LeagueRecentMatches.vue'
import LeagueArtwork from './LeagueArtwork.vue'
import { gamePhaseLabel } from './game-phase'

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
  return gamePhaseLabel(client.gameflow.phase, english.value)
})

const quickSettings = computed(() => [
  {
    id: 'accept', icon: 'ok', label: english.value ? 'Auto-accept matches' : '自动接受对局',
    description: english.value ? 'Confirm when a match is found.' : '找到对局后自动确认',
    value: autoGameflow.settings.autoAcceptEnabled,
    apply: (value: boolean) => autoGameflowRenderer.setAutoAcceptEnabled(value)
  },
  {
    id: 'aux', icon: 'mini', label: english.value ? 'Companion window' : '小型辅助面板',
    description: english.value ? 'Open in lobby and champ select.' : '进房和选人时自动打开',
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
  padding: 0 var(--hk-pad) 6px;
  color: var(--hk-ink);
  font-size: 14px;
  line-height: 1.45;
  --hk-row: clamp(56px, 8.5vh, 80px);
  --gap: clamp(12px, 1.25vw, 20px);
}
h1,h2,p { margin: 0; }
.popover-tools { display: grid; grid-template-columns: auto auto; gap: 10px; }
header, .hero-actions, .client-status, .lineup, .quick-row, .panel-head, footer, .launcher-list {
  display: flex; align-items: center; gap: 12px;
}
header { gap: 8px; padding: 4px 2px 14px; }
h1 { margin-right: auto; font-size: 24px; font-weight: 700; }
.league-overview button, .league-overview :deep(button.artwork) {
  font: inherit; color: inherit; display: inline-flex; align-items: center; justify-content: center;
  cursor: pointer; background: none; gap: 8px; border: 0; padding: 4px; border-radius: 9px;
}
button:disabled { opacity: .6; cursor: wait; }
button.pill, .league-overview :deep(button.artwork), .lineup {
  background: var(--hk-glass), var(--hk-veil);
  box-shadow: var(--hk-bevel); backdrop-filter: var(--hk-blur);
  border-radius: var(--hk-radius);
}
button.pill, .league-overview :deep(button.artwork) {
  min-height: 38px; padding-inline: 16px; font-weight: 600;
  transition: background-color 140ms ease-out, transform 140ms ease-out;
}
button.pill:hover, .league-overview :deep(button.artwork:hover) { background-color: var(--hk-surface); }
button.pill:active { transform: scale(.975); }
button.round { width: 38px; padding: 0; }
button.lookup-row { justify-content: flex-start; width: clamp(165px,17vw,248px); font-size: 13px; font-weight: 500; color: var(--hk-muted); }
.hero {
  position: relative; isolation: isolate; overflow: hidden;
  min-height: clamp(172px, calc(53vh - 172px), 378px);
  padding: clamp(22px, 2.6vw, 40px);
  display: flex; flex-direction: column; align-items: flex-start; justify-content: center;
  gap: 14px; box-sizing: border-box;
  border-radius: 22px; background-color: var(--hk-wash);
  box-shadow: 0 10px 30px var(--hk-shadow);
}
.hero::before, .hero::after { content: ''; position: absolute; inset: 0; pointer-events: none; z-index: -1; }
.hero::before {
  left: var(--hk-scene-left);
  background: var(--hk-art) center 7% / cover no-repeat;
}
.hero::after {
  background: linear-gradient(95deg,var(--hk-wash) 19%,color-mix(in srgb,var(--hk-wash) 87%,transparent) 33%,transparent 61%),
    linear-gradient(0deg,#08284f40,transparent 38%);
  box-shadow: inset 0 0 0 1px var(--hk-rim), inset 0 1px 2px var(--hk-edge);
  border-radius: inherit;
}
.client-status,.missing-client { color: var(--hk-muted); font-size: 13px; font-weight: 520; gap: 10px; }
.client-status i { height: 8px; width: 8px; background: currentColor; border-radius: 50%; }
.client-status .online { background: var(--hk-positive); box-shadow: 0 0 0 4px color-mix(in srgb,var(--hk-positive) 13%,transparent); }
.client-status .connecting { background: #ffb13b; }
.client-status span { padding-left: 10px; border-left: 1px solid var(--hk-line); color: var(--hk-ink); }
.hero h2 { font-size: clamp(32px,3.55vw,56px); line-height: 1.18; letter-spacing: -.025em; font-weight: 740; }
.lineup {
  position: absolute; right: var(--gap); bottom: var(--gap);
  padding: 9px 14px; gap: 9px; border-radius: 17px;
  font-size: 12px; font-weight: 620;
}
.lineup > span { padding-right: 4px; }
.lineup > div {
  position: relative;
  width: clamp(31px,2.7vw,40px); aspect-ratio: 1; display: grid; place-items: center; overflow: hidden;
  border-radius: 50%; border: 1px solid #fff5; background: #13223f66;
}
.lineup :deep(.lcu-image) { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
.lineup :deep(.lcu-image-placeholder) { display: none; }
.lineup .own { outline: 2px solid #ffd277; outline-offset: 1px; }
.hero-actions { margin-top: 10px; }
.hero-actions button { min-height: 42px; padding-inline: 18px; }
button.primary { background: linear-gradient(120deg,#c6f2ff,#87c4ff); color: #092444; box-shadow: inset 0 1px 1px #fff9,0 6px 22px #137ddb2b; }
:global([data-theme='light'] .league-overview button.primary) { background: linear-gradient(115deg,#086bd0,#0354b6); color: white; }
button.primary:hover { filter: brightness(1.07); }
.league-overview :deep(button.artwork) {
  position: absolute; top: var(--gap); right: var(--gap); max-width: 36%;
  font-size: 12px; min-height: 32px; padding: 5px 12px; border-radius: 16px;
}
.league-overview :deep(button.artwork span) { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.league-overview :deep(button.artwork svg),footer :deep(svg),.hero-actions button :deep(svg:last-child:not(:first-child)) { width: 15px; }
.overview-columns {
  margin-top: var(--gap); display: grid; gap: var(--gap);
  grid-template-columns: minmax(0, 4fr) minmax(0, 5fr);
}
.overview-panel {
  display: flex; flex-direction: column;
  border-radius: var(--hk-corner);
  background: var(--hk-glass), var(--hk-panel);
  padding: 16px clamp(14px,1.75vw,26px) 10px;
  backdrop-filter: var(--hk-blur); box-shadow: var(--hk-bevel);
}
.panel-head { justify-content: space-between; padding-bottom: 10px; min-height: 32px; border-bottom: 1px solid var(--hk-line); }
.panel-head h2 { font-size: 18px; font-weight: 680; }
.panel-head button { gap: 2px; font-size: 13px; color: var(--hk-action); }
.panel-head button :deep(svg) { width: 14px; }
.panel-head button:hover, footer button:hover { background: var(--hk-hover); }
.match-head { gap: 10px; flex-wrap: wrap; }
.match-head .match-filter {
  padding: 4px 8px; gap: 4px; font-size: 12px; background: var(--hk-tint);
  font-variant-numeric: tabular-nums;
}
.match-head .all-history { margin-left: auto; }
.quick-row { min-height: var(--hk-row); position: relative; flex: 1; }
.quick-row + .quick-row::before { content: ''; position: absolute; top: 0; left: 48px; right: 0; height: 1px; background: var(--hk-line); }
.tile {
  display: grid; place-items: center; width: 36px; height: 36px; border-radius: 11px; flex: none;
  color: var(--hk-action);
  background: linear-gradient(150deg,var(--hk-glint),transparent),var(--hk-tint);
  box-shadow: inset 0 1px 1px var(--hk-rim),inset 0 0 0 1px var(--hk-line);
}
.setting-text { flex: 1; padding-block: 6px; }
.setting-text strong { font-weight: 630; }
.setting-text p { margin-top: 3px; color: var(--hk-muted); font-size: 12px; }
.quick-row :deep(.n-switch__rail) { min-width: 40px; height: 23px; border-radius: 20px; }
.quick-row :deep(.n-switch__button) { width: 19px; height: 19px; border-radius: 50%; }
footer { min-height: 48px; font-size: 13px; color: var(--hk-muted); flex-wrap: wrap; gap: 8px; }
footer > button { margin-right: auto; }
.launcher-list { flex-wrap: wrap; }
.launcher-button img { width: 16px; height: 16px; }
footer :deep(.n-button) { color: inherit; }
footer :deep(.league-update) { flex-wrap: wrap; }
@media (max-height: 710px), (max-width: 970px) {
  header { padding-block: 1px 9px; }
  .hero { min-height: clamp(144px, 26vh, 196px); padding-block: 16px; gap: 9px; }
  .hero h2 { font-size: clamp(30px,3.4vw,40px); }
  .hero-actions { margin-top: 4px; gap: 8px; }
  .hero-actions button { min-height: 36px; padding-inline: 12px; }
  .overview-panel { padding-block: 10px 5px; }
  .panel-head { padding-bottom: 6px; }
  .lineup { padding: 7px 10px; gap: 7px; }
  .lineup > span { display: none; }
  footer { min-height: 38px; }
}
@media (max-width: 1080px) {
  .quick-row, .quick-row :deep(.automatic-update) { gap: 7px; }
  .quick-row .tile { width: 32px; height: 32px; border-radius: 10px; }
  .quick-row + .quick-row::before { left: 39px; }
  .panel-head { gap: 5px; }
  .panel-head h2 { font-size: 16px; }
  .overview-columns { grid-template-columns: minmax(0, 48fr) minmax(0, 52fr); }
}
@media (max-height: 650px) {
  .league-overview { --gap: 10px; --hk-row: 53px; padding-bottom: 0; }
  header { padding-block: 0 6px; }
  .hero { min-height: 144px; }
  .overview-panel { padding-block: 7px 3px; }
  .panel-head { min-height: 30px; padding-bottom: 4px; }
  .quick-row { min-height: 53px; }
  .setting-text, .quick-row :deep(.automatic-update-label) { padding-block: 4px; }
  footer { min-height: 36px; }
}
@media (max-width: 830px) {
  .overview-columns { grid-template-columns: minmax(0, 1fr); }
  button.lookup-row { width: auto; }
  header, .hero-actions { flex-wrap: wrap; }
  .hero:has(.lineup) { padding-bottom: 72px; }
  .lineup { left: 20px; right: auto; }
}
@media (prefers-reduced-motion: reduce) {
  button.pill, .league-overview :deep(button.artwork) { transition: none; }
  button.pill:active { transform: none; }
}
@media (forced-colors: active) {
  .hero::before, .hero::after { background: none; }
}
</style>
