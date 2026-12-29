<template>
  <slot name="header" :options="modeOptions" :current="currentMode" :change-mode="changeMode" />
  <ol v-if="matches.length" class="recent-matches" :class="{ 'has-pages': currentMode.count > pageSize }">
    <li v-for="match in matches" :key="match.gameId" class="recent-entry">
      <button type="button" class="recent-row" aria-haspopup="dialog"
        :data-hkslgt-home-match-id="match.gameId" @click="openDetails(match.gameId)">
        <span class="recent-avatar" aria-hidden="true">
          <span class="recent-avatar-fallback">{{ client.gameData.champions[match.championId]?.name?.slice(0, 2) || match.championId }}</span>
          <LcuImage :src="championIconUri(match.championId)" alt="" />
        </span>
        <span class="recent-champion">
          <strong :title="client.gameData.championName(match.championId)">
            {{ client.gameData.championName(match.championId) }}
          </strong>
          <span class="recent-secondary">
            {{ modeName(match.gameMode) }}
          </span>
        </span>
        <span class="recent-score">
          <strong>{{ match.kills }} / {{ match.deaths }} / {{ match.assists }}</strong>
          <span class="recent-secondary">{{ durationText(match.gameDuration) }}</span>
        </span>
        <span class="recent-result">
          <strong :data-outcome="match.outcome">{{ outcomeText[match.outcome][english ? 1 : 0] }}</strong>
          <time class="recent-secondary" :datetime="new Date(match.gameCreation).toISOString()"
            :title="matchDate.format(match.gameCreation)">
            {{ ageText(match.gameCreation) }}
          </time>
        </span>
        <span class="recent-chevron" aria-hidden="true"></span>
      </button>
    </li>
  </ol>
  <div v-if="matches.length && status !== 'unavailable'" class="recent-paging">
    <span aria-live="polite">
      {{ english ? 'Last 20 games' : '最近 20 场' }} · {{ offset + 1 }}–{{ offset + matches.length }} / {{ currentMode.count }}
    </span>
    <template v-if="currentMode.count > pageSize">
      <button type="button" :disabled="offset === 0" @click="turnPage(-1)">{{ english ? 'Newer' : '上一页' }}</button>
      <button type="button" :disabled="offset + pageSize >= currentMode.count" @click="turnPage(1)">{{ english ? 'Older' : '下一页' }}</button>
    </template>
  </div>
  <div v-if="!matches.length || status === 'unavailable'" :class="matches.length ? 'recent-notice' : 'recent-status'" role="status">
    <span>{{ statusText }}</span>
    <NButton v-if="status === 'unavailable'" size="small" @click="retry">{{ english ? 'Retry' : '重试' }}</NButton>
  </div>

  <MatchPreviewer :show="selectedId !== null" :summary="previewSummary" :details="previewTimeline"
    :puuid="previewPuuid || puuid" :hide-privacy="app.settings.streamerMode"
    :loading-summary="loadingSummary" :loading-details="loadingTimeline" :shadowless="app.colorTheme === 'light'"
    :aria-label="english ? 'Match details' : '对局详情'"
    @update:show="updateDetailsVisibility" @load-details="loadTimeline"
    @navigate-to-summoner-by-puuid="openPlayerHistory" />
</template>

<script setup lang="ts">
import { PlayerTabsRenderer } from '@main-window/shards/player-tabs'
import LcuImage from '@renderer-shared/components/LcuImage.vue'
import MatchPreviewer from '@renderer-shared/components/match-preview/MatchPreviewer.vue'
import { useInstance } from '@renderer-shared/shards'
import { useAppCommonStore } from '@renderer-shared/shards/app-common/store'
import { LeagueClientRenderer } from '@renderer-shared/shards/league-client'
import { championIconUri } from '@renderer-shared/shards/league-client/game-data-assets'
import { useLeagueClientStore } from '@renderer-shared/shards/league-client/store'
import { useSgpStore } from '@renderer-shared/shards/sgp/store'
import { computeWinResult, type WinResult } from '@shared/data-adapter/match-history/win-result'
import type { LcuGameSummary, LcuGameTimeline, LcuOrSgpGameSummary } from '@shared/data-adapter/wrapper'
import type { Game } from '@shared/types/league-client/match-history'
import { NButton } from 'naive-ui'
import { computed, nextTick, onActivated, onDeactivated, onScopeDispose, ref, shallowRef, watch } from 'vue'

const props = defineProps<{ english: boolean }>()

const app = useAppCommonStore()
const client = useLeagueClientStore()
const api = useInstance(LeagueClientRenderer).api.matchHistory
const { navigateToTabByPuuid } = useInstance(PlayerTabsRenderer).useNavigateToTab()
const sgp = useSgpStore()
const puuid = computed(() => client.summoner.me?.puuid || '')
const sessionKey = computed(() => {
  const auth = client.auth as (NonNullable<typeof client.auth> & { processCreationTime?: string }) | null
  const server = sgp.availability.sgpServerId
  return client.isConnected && auth?.pid && server && puuid.value
    ? [auth.pid, auth.processCreationTime, server, puuid.value].join(':')
    : ''
})

type AramMode = 'ARAM' | 'KIWI'
type ModeFilter = AramMode | 'all'
type RecentMatch = Pick<Game, 'gameId' | 'gameCreation' | 'gameDuration'> & {
  gameMode: AramMode
  championId: number
  outcome: WinResult
  kills: number
  deaths: number
  assists: number
}

const active = ref(true)
onActivated(() => { active.value = true })
onDeactivated(() => { active.value = false })

const page = shallowRef<RecentMatch[]>([])
const filter = ref<ModeFilter>('all')
const modeOptions = computed(() => (['all', 'KIWI', 'ARAM'] as const).map(key => {
  const count = key === 'all' ? page.value.length : page.value.filter(row => row.gameMode === key).length
  const title = key === 'all' ? (props.english ? 'All ARAM' : '全部大乱斗') : modeName(key)
  const short = key === 'all' ? (props.english ? 'All' : '全部')
    : key === 'KIWI' ? (props.english ? 'Mayhem' : '海斗') : (props.english ? 'ARAM' : '极地')
  return { key, count, label: title + ' · ' + count, short: short + ' · ' + count }
}))
const currentMode = computed(() => modeOptions.value.find(option => option.key === filter.value)!)
const pageSize = 4
const offset = ref(0)
const filtered = computed(() => page.value.filter(row => filter.value === 'all' || row.gameMode === filter.value))
const matches = computed(() => filtered.value.slice(offset.value, offset.value + pageSize))
const selectedId = ref<number | null>(null)
const previewSummary = shallowRef<LcuGameSummary | null>(null)
const previewTimeline = shallowRef<LcuGameTimeline | null>(null)
const previewPuuid = ref('')
const loadingSummary = ref(false)
const loadingTimeline = ref(false)
let summaryRequest: AbortController | undefined
let timelineRequest: AbortController | undefined

function changeMode(key: ModeFilter) {
  closeDetails()
  filter.value = key
  offset.value = 0
}

function turnPage(direction: -1 | 1) {
  const next = offset.value + direction * pageSize
  if (next >= 0 && next < filtered.value.length) {
    closeDetails()
    offset.value = next
  }
}

function closeDetails() {
  summaryRequest?.abort()
  timelineRequest?.abort()
  summaryRequest = undefined
  timelineRequest = undefined
  selectedId.value = null
  previewSummary.value = null
  previewTimeline.value = null
  previewPuuid.value = ''
  loadingSummary.value = false
  loadingTimeline.value = false
}

function updateDetailsVisibility(show: boolean) {
  if (!show) closeDetails()
}

function openPlayerHistory(player: string) {
  closeDetails()
  void navigateToTabByPuuid(player)
}

async function openDetails(gameId: number) {
  const session = sessionKey.value
  const player = puuid.value.toLowerCase()
  if (!active.value || !session || !matches.value.some(match => match.gameId === gameId)) return

  closeDetails()
  selectedId.value = gameId
  const controller = new AbortController()
  summaryRequest = controller
  loadingSummary.value = true
  try {
    const { data } = await api.getGame(gameId, { signal: controller.signal })
    if (controller.signal.aborted || session !== sessionKey.value || selectedId.value !== gameId) return
    if (data?.gameId !== gameId || !projectMatch(data, player)) return

    previewPuuid.value = data.participantIdentities.find(identity =>
      typeof identity?.player?.puuid === 'string' && identity.player.puuid.toLowerCase() === player
    )?.player?.puuid ?? ''
    previewSummary.value = { gameId, source: 'lcu', data }
  } catch {
    // The shared previewer displays its unavailable state after loading ends.
  } finally {
    if (summaryRequest === controller) {
      summaryRequest = undefined
      loadingSummary.value = false
    }
  }
}

async function loadTimeline(summary: LcuOrSgpGameSummary) {
  const session = sessionKey.value
  if (summary.source !== 'lcu' || summary !== previewSummary.value || !session ||
    !active.value || timelineRequest || previewTimeline.value) return
  const { gameId } = summary
  const controller = new AbortController()
  timelineRequest = controller
  loadingTimeline.value = true
  try {
    const { data } = await api.getTimeline(gameId, { signal: controller.signal })
    if (controller.signal.aborted || session !== sessionKey.value || selectedId.value !== gameId) return
    if (Array.isArray(data?.frames)) previewTimeline.value = { gameId, source: 'lcu', data }
  } catch {
    // A failed timeline leaves the rest of the match available.
  } finally {
    if (timelineRequest === controller) {
      loadingTimeline.value = false
      // Shared tabs request details when loading changes. Suppress that immediate
      // repeat, then allow the user's refresh button to request another attempt.
      await nextTick()
      if (timelineRequest === controller) timelineRequest = undefined
    }
  }
}

function modeName(mode: AramMode) {
  if (mode === 'KIWI') return props.english ? 'ARAM Mayhem' : '海克斯大乱斗'
  return props.english ? 'ARAM' : '极地大乱斗'
}

const status = ref<'idle' | 'loading' | 'ready' | 'unavailable'>('idle')
const statusText = computed(() => {
  switch (status.value) {
    case 'loading': return props.english ? 'Loading recent matches…' : '正在读取近期战绩…'
    case 'ready': {
      const name = filter.value === 'all' ? (props.english ? 'ARAM' : '大乱斗') : modeName(filter.value)
      return props.english ? `No verified ${name} records in the last 20 games.` : `最近 20 场中没有可确认的${name}记录。`
    }
    case 'unavailable':
      if (matches.value.length) return props.english ? 'Refresh failed. Showing previous results.' : '刷新失败，仍显示上次的战绩。'
      return props.english ? 'Recent matches are temporarily unavailable.' : '暂时无法读取近期战绩。'
    default: return props.english ? 'Sign in to the League client to view your matches.' : '登录英雄联盟客户端后可查看战绩。'
  }
})

let request: AbortController | undefined
watch(
  [active, sessionKey, () => client.gameflow.phase === 'EndOfGame'],
  ([visible, session, postGame], [wasVisible, previousSession, wasPostGame]) => {
    if (!visible || !session || session !== previousSession) {
      request?.abort()
      changeMode('all')
      page.value = []
      status.value = 'idle'
    }
    if (visible && session && (!wasVisible || session !== previousSession || (postGame && !wasPostGame))) {
      void loadMatches(session)
    }
  },
  { immediate: true }
)
onScopeDispose(() => {
  request?.abort()
  closeDetails()
})

function retry() {
  if (status.value === 'unavailable' && active.value && sessionKey.value) void loadMatches(sessionKey.value)
}

async function loadMatches(session: string) {
  request?.abort()
  const controller = new AbortController()
  request = controller
  const player = puuid.value.toLowerCase()
  const isCurrent = () => !controller.signal.aborted && active.value && sessionKey.value === session
  status.value = 'loading'
  try {
    // Project only this page. Changing mode must not trigger another client read.
    const { data } = await api.getMatchHistory(player, 0, 19, { signal: controller.signal })
    if (!isCurrent()) return

    const games = data.games.games
    if (!Array.isArray(games)) throw new Error('Invalid match history page')
    const aramGames = games.slice(0, 20).filter(game => game?.gameMode === 'ARAM' || game?.gameMode === 'KIWI')
    const rows = new Map<number, RecentMatch>()
    for (const game of aramGames) {
      const row = projectMatch(game, player)
      if (row && !rows.has(row.gameId)) rows.set(row.gameId, row)
    }
    if (aramGames.length && !rows.size) {
      status.value = 'unavailable'
      return
    }
    page.value = [...rows.values()].sort((a, b) => b.gameCreation - a.gameCreation)
    const selectedIndex = filtered.value.findIndex(row => row.gameId === selectedId.value)
    if (selectedIndex >= 0) offset.value = Math.floor(selectedIndex / pageSize) * pageSize
    else if (offset.value >= filtered.value.length) offset.value = 0
    if (selectedIndex < 0 && selectedId.value !== null) closeDetails()
    status.value = 'ready'
  } catch {
    if (isCurrent()) status.value = 'unavailable'
  } finally {
    if (request === controller) request = undefined
  }
}

function projectMatch(game: Game, player: string): RecentMatch | null {
  const { gameId, gameCreation, gameDuration, gameMode } = game
  if (gameMode !== 'ARAM' && gameMode !== 'KIWI') return null
  if (!Number.isSafeInteger(gameId) || gameId <= 0 ||
    !Number.isSafeInteger(gameCreation) || gameCreation <= 0 || gameCreation > 8.64e15 ||
    !Number.isSafeInteger(gameDuration) || gameDuration <= 0 ||
    !Array.isArray(game.participantIdentities) || !Array.isArray(game.participants)) return null

  const identities = game.participantIdentities.filter(identity =>
    typeof identity?.player?.puuid === 'string' && identity.player.puuid.toLowerCase() === player
  )
  const participantId = identities[0]?.participantId
  if (!participantId || !Number.isSafeInteger(participantId) || participantId < 0 || identities.length !== 1) return null
  const matchingIds = game.participantIdentities.filter(identity => identity?.participantId === participantId)
  if (matchingIds.length !== 1) return null

  const participants = game.participants.filter(participant => participant?.participantId === participantId)
  const participant = participants[0]
  if (participants.length !== 1 || !participant?.stats ||
    !Number.isSafeInteger(participant.championId) || participant.championId <= 0) return null

  const { kills, deaths, assists, win } = participant.stats
  if (![kills, deaths, assists].every(value => Number.isSafeInteger(value) && value >= 0) ||
    typeof win !== 'boolean') return null

  const endOfGameResult = typeof game.endOfGameResult === 'string' ? game.endOfGameResult : undefined

  return {
    gameId, gameCreation, gameDuration, gameMode,
    championId: participant.championId,
    outcome: computeWinResult(endOfGameResult, participant.stats).result,
    kills, deaths, assists
  }
}

const outcomeText = {
  win: ['胜利', 'Win'],
  loss: ['失败', 'Loss'],
  remake: ['重开', 'Remake'],
  abort: ['中止', 'Aborted']
}

const locale = computed(() => props.english ? 'en' : 'zh-CN')
const matchDate = computed(() => new Intl.DateTimeFormat(locale.value, {
  dateStyle: 'medium', timeStyle: 'short'
}))
const relativeDate = computed(() => new Intl.RelativeTimeFormat(locale.value, {
  numeric: 'auto', style: 'short'
}))

function ageText(startedAt: number) {
  const minutes = Math.max(0, Math.floor((Date.now() - startedAt) / 60_000))
  if (minutes === 0) return props.english ? 'Just now' : '刚刚'
  if (minutes < 60) return relativeDate.value.format(-minutes, 'minute')
  if (minutes < 1440) return relativeDate.value.format(-Math.floor(minutes / 60), 'hour')
  return relativeDate.value.format(-Math.floor(minutes / 1440), 'day')
}

function durationText(seconds: number) {
  return Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0')
}
</script>

<style scoped>
.recent-matches {
  --match-avatar-size: clamp(34px, 3.35vw, 42px);
  --match-gap: clamp(7px, 1vw, 13px);
  list-style: none;
  margin: 0;
  padding: 0;
}

.recent-row {
  position: relative;
  display: grid;
  grid-template-columns: var(--match-avatar-size) minmax(0, 1.2fr) minmax(max-content, .8fr) minmax(max-content, .65fr) 7px;
  align-items: center;
  column-gap: var(--match-gap);
  width: 100%;
  min-height: var(--hk-row, 66px);
  padding: 4px 2px 4px 0;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: var(--hk-ink);
  cursor: pointer;
  font: inherit;
  text-align: left;
}

.recent-entry + .recent-entry .recent-row::before {
  content: '';
  position: absolute;
  top: 0;
  right: 0;
  left: calc(var(--match-avatar-size) + var(--match-gap));
  border-top: 1px solid var(--hk-line);
}
.recent-row:hover { background: color-mix(in srgb, var(--hk-ink) 6%, transparent); }
.recent-row:focus-visible { outline: 2px solid var(--hk-win); outline-offset: -2px; }

.recent-avatar {
  position: relative;
  display: grid;
  place-items: center;
  width: var(--match-avatar-size);
  height: var(--match-avatar-size);
  overflow: hidden;
  border-radius: 12px;
  background: color-mix(in srgb, var(--hk-ink) 10%, transparent);
}
.recent-avatar-fallback { color: var(--hk-ink); font-size: 12px; font-weight: 650; }
.recent-avatar :deep(.lcu-image) {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.recent-avatar :deep(.lcu-image-placeholder) { display: none; }

.recent-champion, .recent-score, .recent-result { min-width: 0; }
.recent-row strong, .recent-secondary { display: block; white-space: nowrap; }
.recent-champion > * { overflow: hidden; text-overflow: ellipsis; }
.recent-row strong { font-size: 14px; font-weight: 650; line-height: 1.3; }
.recent-secondary { margin-top: 3px; color: var(--hk-muted); font-size: 12px; line-height: 1.2; }
.recent-score { font-variant-numeric: tabular-nums; }
.recent-result { text-align: right; }
[data-outcome] {
  display: inline-block;
  width: fit-content;
  padding: 2px 9px;
  margin-left: auto;
  background: color-mix(in srgb, currentColor 11%, transparent);
  border-radius: 7px;
}
.recent-result [data-outcome] { font-size: 12px; }
.recent-paging { border-top: 1px solid var(--hk-line); }
@media (max-width: 1000px) {
  .recent-matches { --match-avatar-size: 32px; --match-gap: 7px; }
  .recent-row strong { font-size: 13px; }
  .recent-paging { gap: 2px; flex-wrap: wrap; }
  .recent-paging button { padding-inline: 4px; }
}
[data-outcome='win'] { color: var(--hk-win); }
[data-outcome='loss'] { color: var(--hk-loss); }
.recent-chevron {
  width: 6px;
  height: 6px;
  box-sizing: border-box;
  border: solid var(--hk-muted);
  border-width: 1px 1px 0 0;
  transform: rotate(45deg);
}
.recent-status, .recent-notice {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  color: var(--hk-muted);
  text-align: center;
}
.recent-status, .recent-matches.has-pages { min-height: calc(4 * var(--hk-row, 66px)); }
.recent-status { flex-direction: column; }
.recent-notice { padding-block: 5px; font-size: 12px; }
.recent-paging {
  display: flex;
  align-items: center;
  gap: 6px;
  min-height: 32px;
  color: var(--hk-muted);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
.recent-paging span { margin-right: auto; }
.recent-paging button {
  background: transparent;
  color: var(--hk-action);
  border: 0;
  border-radius: 8px;
  padding: 5px 7px;
  cursor: pointer;
  font: inherit;
}
.recent-paging button:disabled { color: var(--hk-muted); opacity: .65; cursor: default; }
.recent-paging button:enabled:hover { background: var(--hk-tint); }
</style>
