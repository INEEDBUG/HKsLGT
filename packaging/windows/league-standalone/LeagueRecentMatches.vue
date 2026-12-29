<template>
  <slot name="header" :options="modeOptions" :current="currentMode" :change-mode="changeMode" />
  <ol v-if="matches.length" class="recent-matches" :class="{ 'has-pages': currentMode.count > pageSize }">
    <li v-for="match in matches" :key="match.gameId" class="recent-entry">
      <button type="button" class="recent-row" aria-haspopup="dialog" @click="selectedId = match.gameId">
        <span class="recent-avatar" aria-hidden="true">
          <img :key="match.championId" :src="LeagueClientRenderer.url(championIconUri(match.championId))"
            alt="" draggable="false" referrerpolicy="no-referrer" @error="hideAvatar" />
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

  <NModal :show="!!selected" preset="card" role="dialog" :aria-label="english ? 'Match details' : '对局详情'"
    style="width: min(502px, calc(100vw - 32px))" @update:show="closeDetails">
    <template #header>
      <div v-if="selected" class="match-heading">
        <img :src="LeagueClientRenderer.url(championIconUri(selected.championId))" alt=""
          referrerpolicy="no-referrer" @error="hideAvatar" />
        <span>{{ client.gameData.championName(selected.championId) }}</span>
        <strong :data-outcome="selected.outcome">{{ outcomeText[selected.outcome][english ? 1 : 0] }}</strong>
      </div>
    </template>
    <div v-if="selected" class="match-details">
      <p>{{ modeName(selected.gameMode) }} · {{ matchDate.format(selected.gameCreation) }} · {{ durationText(selected.gameDuration) }}</p>
      <dl>
        <div><dt>{{ english ? 'Kills / Deaths / Assists' : '击杀 / 死亡 / 助攻' }}</dt>
          <dd>{{ selected.kills }} / {{ selected.deaths }} / {{ selected.assists }}</dd></div>
        <div><dt>{{ english ? 'Champion level' : '英雄等级' }}</dt><dd>{{ statText(selected.champLevel) }}</dd></div>
        <div><dt>{{ english ? 'Damage to champions' : '对英雄伤害' }}</dt><dd>{{ statText(selected.totalDamageDealtToChampions) }}</dd></div>
        <div><dt>{{ english ? 'Damage taken' : '承受伤害' }}</dt><dd>{{ statText(selected.totalDamageTaken) }}</dd></div>
        <div><dt>{{ english ? 'Gold earned' : '获得金币' }}</dt><dd>{{ statText(selected.goldEarned) }}</dd></div>
        <div><dt>{{ english ? 'Minions killed' : '击杀小兵' }}</dt><dd>{{ statText(selected.totalMinionsKilled) }}</dd></div>
        <div v-for="group in buildGroups" :key="group.kind" class="match-build">
          <dt>{{ group.label }}</dt>
          <dd v-if="group.entries.length" class="build-grid">
            <span v-for="(entry, slot) in group.entries" :key="slot" class="build-entry">
              <LcuImage class="build-icon" :src="entry.icon" alt="" aria-hidden="true"
                :fallback-kind="group.kind === 'items' ? 'item' : undefined" :fallback-id="entry.id" />
              {{ entry.name }}
            </span>
          </dd>
          <dd v-else>{{ english ? 'Not provided by the client' : '客户端未提供' }}</dd>
        </div>
      </dl>
      <p v-if="status === 'unavailable'" role="status">{{ statusText }}</p>
      <p>{{ english ? 'Your own stats from the League client. Names use the current catalog. Unknown entries show their ID.'
        : '仅显示客户端提供的本人数据。名称来自当前目录，无法确认时显示编号。' }}</p>
    </div>
  </NModal>
</template>

<script setup lang="ts">
import LcuImage from '@renderer-shared/components/LcuImage.vue'
import { useInstance } from '@renderer-shared/shards'
import { LeagueClientRenderer } from '@renderer-shared/shards/league-client'
import { championIconUri } from '@renderer-shared/shards/league-client/game-data-assets'
import { useLeagueClientStore } from '@renderer-shared/shards/league-client/store'
import { useSgpStore } from '@renderer-shared/shards/sgp/store'
import { computeWinResult, type WinResult } from '@shared/data-adapter/match-history/win-result'
import type { Game } from '@shared/types/league-client/match-history'
import { NButton, NModal } from 'naive-ui'
import { computed, onActivated, onDeactivated, onScopeDispose, ref, shallowRef, watch } from 'vue'

const props = defineProps<{ english: boolean }>()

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
type ModeFilter = AramMode | 'all'
type RecentMatch = Pick<Game, 'gameId' | 'gameCreation' | 'gameDuration'> & {
  gameMode: AramMode
  championId: number
  outcome: WinResult
  kills: number
  deaths: number
  assists: number
  champLevel: number | null
  totalDamageDealtToChampions: number | null
  totalDamageTaken: number | null
  goldEarned: number | null
  totalMinionsKilled: number | null
  itemIds: number[]
  augmentIds: number[]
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
const selected = computed(() => matches.value.find(match => match.gameId === selectedId.value))

function changeMode(key: ModeFilter) {
  selectedId.value = null
  filter.value = key
  offset.value = 0
}

function turnPage(direction: -1 | 1) {
  const next = offset.value + direction * pageSize
  if (next >= 0 && next < filtered.value.length) offset.value = next
}

function closeDetails(show: boolean) {
  if (!show) selectedId.value = null
}

function modeName(mode: AramMode) {
  if (mode === 'KIWI') return props.english ? 'ARAM Mayhem' : '海克斯大乱斗'
  return props.english ? 'ARAM' : '极地大乱斗'
}

function statText(value: number | null) {
  return value === null ? '—' : value.toLocaleString(locale.value)
}

function buildEntries(ids: number[], kind: 'items' | 'augments') {
  return ids.map(id => {
    // The shared catalog also includes Arena. Follow the pinned history filter's KIWI range.
    const item = kind === 'items' ? client.gameData.items[id] : undefined
    const augment = kind === 'augments' && id >= 1001 && id <= 3000 ? client.gameData.augments[id] : undefined
    const name = item?.id === id ? item.name?.trim() : augment?.id === id ? augment.nameTRA?.trim() : ''
    const icon = item?.id === id ? item.iconPath : augment?.id === id ? augment.augmentSmallIconPath : undefined
    return { id, name: name || '#' + id, icon: icon?.startsWith('/lol-game-data/assets/') ? icon : undefined }
  })
}

const buildGroups = computed(() => {
  const game = selected.value
  if (!game) return []
  const groups = []
  if (game.gameMode === 'KIWI') {
    groups.push({ kind: 'augments', label: props.english ? 'Mayhem augments' : '本局强化',
      entries: buildEntries(game.augmentIds, 'augments') })
  }
  groups.push({ kind: 'items', label: props.english ? 'Final items' : '最终装备',
    entries: buildEntries(game.itemIds, 'items') })
  return groups
})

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
onScopeDispose(() => request?.abort())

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
    if (!selected.value) selectedId.value = null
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

  const { champLevel, totalDamageDealtToChampions, totalDamageTaken, goldEarned, totalMinionsKilled } = participant.stats
  const count = (value: number) => Number.isSafeInteger(value) && value >= 0 ? value : null
  const { item0, item1, item2, item3, item4, item5, item6, playerAugment1, playerAugment2,
    playerAugment3, playerAugment4, playerAugment5, playerAugment6 } = participant.stats
  const validId = (id: number) => Number.isSafeInteger(id) && id > 0
  return {
    gameId, gameCreation, gameDuration, gameMode,
    itemIds: [item0, item1, item2, item3, item4, item5, item6].filter(validId),
    augmentIds: gameMode === 'KIWI' ? [playerAugment1, playerAugment2, playerAugment3,
      playerAugment4, playerAugment5, playerAugment6].filter(validId) : [],
    championId: participant.championId,
    outcome: computeWinResult(endOfGameResult, participant.stats).result,
    kills, deaths, assists,
    champLevel: count(champLevel), totalDamageDealtToChampions: count(totalDamageDealtToChampions),
    totalDamageTaken: count(totalDamageTaken), goldEarned: count(goldEarned), totalMinionsKilled: count(totalMinionsKilled)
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
  display: block;
  width: var(--match-avatar-size);
  height: var(--match-avatar-size);
  overflow: hidden;
  border-radius: 12px;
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
.match-heading { display: flex; align-items: center; gap: 12px; }
.match-heading strong { margin: 0; font-size: 13px; }
.match-heading img { width: 44px; height: 44px; border-radius: 13px; }
.match-details {
  max-height: calc(100vh - 134px);
  overflow-y: auto;
  font-variant-numeric: tabular-nums;
  color: var(--hk-ink);
}
.match-details dl {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
  margin-block: 16px;
}
.match-details dl > div { padding: 10px 14px; border-radius: 12px; background: var(--hk-hover); }
.match-details dl > div:first-child { background: var(--hk-tint); }
.match-details dl > div:first-child dd { color: var(--hk-action); }
.match-details dl > .match-build { background: transparent; border-top: 1px solid var(--hk-line); border-radius: 0; padding: 10px 0 0; }
.match-details p, .match-details dt { margin: 0; font-size: 13px; color: var(--hk-muted); }
.match-details dd { margin: 2px 0 0; font-size: 19px; font-weight: 650; line-height: 1.3; }
.match-build { grid-column: 1 / -1; }
.match-build dd { font-size: 13px; font-weight: 540; line-height: 1.4; overflow-wrap: anywhere; }
.match-build .build-grid { display: grid; grid-template-columns: repeat(2, minmax(0,1fr)); gap: 7px 14px; margin-top: 8px; }
.build-entry { display: flex; align-items: center; gap: 8px; }
.build-icon { width: 29px; height: 29px; border-radius: 8px; flex: none; object-fit: cover; background: var(--hk-hover); }
.build-icon.lcu-image-placeholder { display: grid; place-items: center; color: var(--hk-muted); }
.build-icon.lcu-image-placeholder::before { content: '?'; }
@media (max-height: 720px) {
  .match-details dl { grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 6px; margin-block: 9px; }
  .match-details dl > div { padding: 6px 9px; }
  .match-details dd { font-size: 16px; }
  .match-details .match-build dd { font-size: 13px; }
  .match-build .build-grid { gap: 4px 12px; margin-top: 4px; }
  .build-icon { width: 26px; height: 26px; }
}
</style>
