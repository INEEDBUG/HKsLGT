<template>
  <ol v-if="matches.length" class="recent-matches">
    <li v-for="match in matches" :key="match.gameId" class="recent-entry">
      <button type="button" class="recent-row" @click="emit('open')">
        <span class="recent-avatar" aria-hidden="true">
          <img :key="match.championId" :src="LeagueClientRenderer.url(championIconUri(match.championId))"
            alt="" draggable="false" referrerpolicy="no-referrer" @error="hideAvatar" />
        </span>
        <span class="recent-champion">
          <strong :title="client.gameData.championName(match.championId)">
            {{ client.gameData.championName(match.championId) }}
          </strong>
          <span class="recent-secondary">
            {{ match.gameMode === 'KIWI' ? (english ? 'ARAM Mayhem' : '海克斯大乱斗') : (english ? 'ARAM' : '极地大乱斗') }}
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
  <p v-else class="recent-status" role="status">{{ statusText }}</p>
</template>

<script setup lang="ts">
import { useInstance } from '@renderer-shared/shards'
import { LeagueClientRenderer } from '@renderer-shared/shards/league-client'
import { championIconUri } from '@renderer-shared/shards/league-client/game-data-assets'
import { useLeagueClientStore } from '@renderer-shared/shards/league-client/store'
import { useSgpStore } from '@renderer-shared/shards/sgp/store'
import { computeWinResult, type WinResult } from '@shared/data-adapter/match-history/win-result'
import type { Game } from '@shared/types/league-client/match-history'
import { computed, onActivated, onDeactivated, onScopeDispose, ref, shallowRef, watch } from 'vue'

const props = defineProps<{ english: boolean }>()
const emit = defineEmits<{ open: [] }>()

const client = useLeagueClientStore()
const api = useInstance(LeagueClientRenderer).api.matchHistory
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

const matches = shallowRef<RecentMatch[]>([])
const status = ref<'idle' | 'loading' | 'ready' | 'unavailable'>('idle')
const statusText = computed(() => {
  switch (status.value) {
    case 'loading': return props.english ? 'Loading recent matches…' : '正在读取近期战绩…'
    case 'ready': return props.english ? 'No ARAM matches in the recent record.' : '最近记录中暂无大乱斗战绩。'
    case 'unavailable': return props.english ? 'Recent matches are temporarily unavailable.' : '暂时无法读取近期战绩。'
    default: return props.english ? 'Sign in to the League client to view your matches.' : '登录英雄联盟客户端后可查看战绩。'
  }
})

let request: AbortController | undefined
watch(
  [active, sessionKey, () => client.gameflow.phase === 'EndOfGame'],
  ([visible, session, postGame], [wasVisible, previousSession, wasPostGame]) => {
    if (!visible || !session) {
      request?.abort()
      matches.value = []
      status.value = 'idle'
    } else if (!wasVisible || session !== previousSession || (postGame && !wasPostGame)) {
      void loadMatches(session)
    }
  },
  { immediate: true }
)
onScopeDispose(() => request?.abort())

async function loadMatches(session: string) {
  request?.abort()
  const controller = new AbortController()
  request = controller
  const player = puuid.value.toLowerCase()
  const isCurrent = () => !controller.signal.aborted && active.value && sessionKey.value === session
  matches.value = []
  status.value = 'loading'
  try {
    // The latest LCU page includes other queues. Use one page and keep up to four ARAM matches.
    const { data } = await api.getMatchHistory(player, 0, 19, { signal: controller.signal })
    if (!isCurrent()) return

    const games = data.games.games
    if (!Array.isArray(games)) throw new Error('Invalid match history page')
    const aramGames = games.filter(game => game?.gameMode === 'ARAM' || game?.gameMode === 'KIWI')
    const rows = new Map<number, RecentMatch>()
    for (const game of aramGames) {
      const row = projectMatch(game, player)
      if (row && !rows.has(row.gameId)) rows.set(row.gameId, row)
    }
    matches.value = [...rows.values()].sort((a, b) => b.gameCreation - a.gameCreation).slice(0, 4)
    status.value = aramGames.length && !matches.value.length ? 'unavailable' : 'ready'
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

function hideAvatar(event: Event) {
  const image = event.currentTarget as HTMLImageElement
  image.hidden = true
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
  min-height: clamp(56px, var(--hk-row, 66px), 86px);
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
  display: block;
  width: var(--match-avatar-size);
  height: var(--match-avatar-size);
  overflow: hidden;
  border-radius: 9px;
  background: color-mix(in srgb, var(--hk-ink) 10%, transparent);
}
.recent-avatar img { display: block; width: 100%; height: 100%; object-fit: cover; }
.recent-avatar img[hidden] { display: none; }

.recent-champion, .recent-score, .recent-result { min-width: 0; }
.recent-row strong, .recent-secondary { display: block; white-space: nowrap; }
.recent-champion > * { overflow: hidden; text-overflow: ellipsis; }
.recent-row strong { font-size: 14px; font-weight: 650; line-height: 1.3; }
.recent-secondary { margin-top: 3px; color: var(--hk-muted); font-size: 12px; line-height: 1.2; }
.recent-score { font-variant-numeric: tabular-nums; }
.recent-result { text-align: right; }
.recent-result [data-outcome='win'] { color: var(--hk-win); }
.recent-result [data-outcome='loss'] { color: var(--hk-loss); }
.recent-chevron {
  width: 6px;
  height: 6px;
  box-sizing: border-box;
  border: solid var(--hk-muted);
  border-width: 1px 1px 0 0;
  transform: rotate(45deg);
}
.recent-status {
  display: grid;
  place-items: center;
  min-height: calc(4 * clamp(56px, var(--hk-row, 66px), 86px));
  margin: 0;
  color: var(--hk-muted);
  text-align: center;
}
</style>
