// The pinned Akari widgets normally consume an Electron PUUID-indexed store.
// Feed the same widgets a scoped view for the native window. Never navigate
// to a player tab, edit a tag or request game details using a roster slot.
export function registerLiveCards(transforms, widgets) {
  const base = widgets + '/player-info-card/'
  const props = [
    'const { puuid } = defineProps<{',
    `import { gameLabel, type LiveCard } from '@main-window/views/league-overview/lineup'
const { puuid, native } = defineProps<{
  native?: LiveCard`
  ]
  const group = [
    'computed(() => mergedPremadeTeams.value.premadeTeamIdMap[puuid])',
    'computed(() => native ? native.group?.premadeId : mergedPremadeTeams.value.premadeTeamIdMap[puuid])'
  ]
  transforms.set(widgets + '/TeamTagsArea.vue', [
    ['const { teamIdentifier } = defineProps<{', `import type { LiveCard, TeamAnalysis } from '@main-window/views/league-overview/lineup'
const { teamIdentifier, native } = defineProps<{
  native?: { english: boolean; stats: TeamAnalysis | null; groups: NonNullable<LiveCard['group']>[] }`],
    ['const teamStats = computed(() => {', `const teamStats = computed(() => {
  if (native) return native.stats`],
    ['const teamPremadeTeams = computed(() => {', `const teamPremadeTeams = computed(() => {
  if (native) return native.groups`],
    ['<TinyPlayerChampionList :puuids="p.puuids" />',
      '<slot name="party" :group="p"><TinyPlayerChampionList :puuids="p.puuids" /></slot>'],
    ['<div class="flex items-center overflow-hidden rounded-sm">', `<div class="flex items-center overflow-hidden rounded-sm" :data-party="native && p.premadeId">
              <span v-if="native && p.source === 'history'" class="mr-1 text-xs">{{ native.english ? 'Likely' : '疑似' }}</span>`],
    ['class="rounded-sm px-1 py-0.5 text-xs leading-3 text-white"', `class="rounded-sm px-1 py-0.5 text-xs leading-3 text-white" :data-party="native && p.premadeId"`],
    ['                t(\'ongoingGame.teamTags.premade\', {\n                  size: p.puuids.length',
      `                (native && p.source === 'history' ? (native.english ? 'Likely ' : '疑似 ') : '') + t('ongoingGame.teamTags.premade', {
                  size: p.puuids.length`]
  ])
  transforms.set(base + 'player-card-tags/TagsArea.vue', [
    props,
    ['<div class="mb-1 flex flex-wrap gap-1">', '<div class="mb-1 flex flex-wrap gap-1" :class="{ \'native-tags\': native }">'],
    ['</template>\n  </div>', '</template>\n    <slot />\n  </div>'],
    ['const playerCardTags = usePlayerCardTags(playerCardTagContext)', `import { computed } from 'vue'
import { AKARI_SCORE_TAG } from './tags/akari-score'
import { GREAT_PERFORMANCE_TAG } from './tags/great-performance'
import { SUSPICIOUS_FLASH_POSITION_TAG } from './tags/suspicious-flash-position'
import { AVERAGE_TEAM_DAMAGE_TAG, AVERAGE_TEAM_DAMAGE_TAKEN_TAG, AVERAGE_TEAM_GOLD_TAG,
  AVERAGE_DAMAGE_GOLD_EFFICIENCY_TAG, AVERAGE_KILL_DAMAGE_EFFICIENCY_TAG,
  AVERAGE_ENEMY_MISSING_PINGS_TAG, AVERAGE_CS_PER_MINUTE_TAG, AVERAGE_VISION_SCORE_TAG, SOLO_KILLS_TAG,
  HIGH_WIN_RATE_TAG, PREMADE_TEAM_TAG, WINNING_STREAK_TAG, LOSING_STREAK_TAG } from './tags/basic'
const originalTags = usePlayerCardTags(playerCardTagContext)
const playerCardTags = computed(() => {
  if (!native) return originalTags.value
  const ctx = playerCardTagContext.value
  const choices = [PREMADE_TEAM_TAG, WINNING_STREAK_TAG, LOSING_STREAK_TAG]
  if (native.analysis?.highWinRate) choices.splice(1, 0, HIGH_WIN_RATE_TAG)
  const player = native.analysis
  const score = player?.performance?.akariScore
  if (native.expanded && score) choices.push(AKARI_SCORE_TAG, GREAT_PERFORMANCE_TAG)
  if (player?.spells) choices.push(SUSPICIOUS_FLASH_POSITION_TAG)
  // Keep detailed indicators in the player panel. Their popovers must
  // report the actual denominator for that metric, not the whole history.
  const metrics = player?.performance?.summary ?? {}
  const counts = new Map()
  function metric(tag, key) {
    if (!native.expanded || !metrics[key]) return
    choices.push(tag)
    counts.set(tag, metrics[key].count)
  }
  metric(AVERAGE_TEAM_DAMAGE_TAG, 'avgChampionDamagePercentageOfTeam')
  metric(AVERAGE_TEAM_DAMAGE_TAKEN_TAG, 'avgDamageTakenPercentageOfTeam')
  metric(AVERAGE_TEAM_GOLD_TAG, 'avgGoldPercentageOfTeam')
  metric(AVERAGE_DAMAGE_GOLD_EFFICIENCY_TAG, 'avgDamageGoldEfficiency')
  metric(AVERAGE_KILL_DAMAGE_EFFICIENCY_TAG, 'avgKillDamageEfficiency')
  metric(AVERAGE_VISION_SCORE_TAG, 'avgVisionScore')
  metric(AVERAGE_ENEMY_MISSING_PINGS_TAG, 'avgEnemyMissingPings')
  metric(SOLO_KILLS_TAG, 'avgSoloKills')
  if (metrics.avgCsPercentageOfTeam) metric(AVERAGE_CS_PER_MINUTE_TAG, 'avgCsPerMinute')
  const summary = Object.fromEntries(Object.entries(metrics).map(([k, v]) => [k, v.value]))
  return choices.flatMap(tag => {
    const rendered = tag.render({
      ...ctx, settings: { ...ctx.settings, showPremadeTeamTag: true, showWinningStreakTag: true,
        showLosingStreakTag: true, showWinRateTeamTag: true, showAkariScoreTag: true,
        showGreatPerformanceTag: true, showSuspiciousFlashPositionTag: true,
        showAverageTeamDamageTag: true, showAverageTeamDamageTakenTag: true,
        showAverageTeamGoldTag: true, showAverageCsPerMinuteTag: true, showSoloKillsTag: true,
        showAverageDamageGoldEfficiencyTag: true, showAverageKillDamageEfficiencyTag: true,
        showAverageEnemyMissingPingsTag: true, showAverageVisionScoreTag: true },
      analysis: player && { ...player, count: counts.get(tag) ?? player.count,
        summary: { ...player.summary, ...summary }, akariScore: score },
      premadeTeamId: native.group?.premadeId
    })
    if (score && rendered?.popover && (tag === AKARI_SCORE_TAG || tag === GREAT_PERFORMANCE_TAG)) {
      rendered.popover.content = <div>{rendered.popover.content}
        <div class="mt-1 text-xs">{native.english ? 'Scored games' : '有效评分样本'} {score.count}/{player.count}</div>
      </div>
    }
    if (rendered?.popover && tag === PREMADE_TEAM_TAG && native.group?.source === 'history') {
      rendered.popover.content = <div class="text-xs">{native.groupNote}</div>
    }
    return rendered ? [{ id: tag.id, ...rendered }] : []
  })
})`]
  ])
  transforms.set(base + 'PlayerInfoCard.vue', [
    group,
    props,
    ['<PlayerInfoCardHeader :puuid="puuid" />', `<PlayerInfoCardHeader :puuid="puuid" :native="native">
      <slot name="actions" />
    </PlayerInfoCardHeader>
    <slot name="context" />`],
    ['<PlayerInfoCardStats :puuid="puuid" />', '<PlayerInfoCardStats v-if="!native || native.analysis" :puuid="puuid" :native="native" />'],
    ['<PlayerInfoCardJunglePathing :puuid="puuid" />', '<PlayerInfoCardJunglePathing v-if="!native" :puuid="puuid" />'],
    ['<PlayerCardTagsArea :puuid="puuid" />', `<PlayerCardTagsArea v-if="!native || native.analysis || native.group" :puuid="puuid" :native="native">
      <slot name="met" />
    </PlayerCardTagsArea>`],
    ['<PlayerInfoCardChampionUsage :puuid="puuid" />', '<PlayerInfoCardChampionUsage :puuid="puuid" :native="native" />'],
    ['<PlayerInfoCardMatchHistory :puuid="puuid" />', `<template v-if="!native || native.analysis">
      <PlayerInfoCardMatchHistory :puuid="puuid" :native="native" />
    </template>
    <slot v-else name="status" />`]
  ])
  transforms.set(base + 'PlayerInfoCardHeader.vue', [
    group,
    props,
    ['<div class="mb-1 flex">', '<div class="mb-1 flex" :class="{ \'native-header\': native }">'],
    ["{{ t('ongoingGame.playerCard.premadePopover', { team: premadeTeamId }) }}",
      "{{ native?.groupNote || t('ongoingGame.playerCard.premadePopover', { team: premadeTeamId }) }}"],
    ['v-if="summoner"','v-if="native ? native.level : summoner"'],
    ['{{ summoner.summonerLevel }}', '{{ native ? native.level : summoner.summonerLevel }}'],
    ['() => summoner.value?.gameName', '() => native?.name || summoner.value?.gameName'],
    ['() => ongoingGame.value.championSelections?.[puuid]', '() => native?.championId || ongoingGame.value.championSelections?.[puuid]'],
    ['v-if="!ongoingGame.streamerMode"', 'v-if="!native && !ongoingGame.streamerMode"'],
    ['<span v-if="playerActionOptions.length"', '<slot v-if="native" /><span v-else-if="playerActionOptions.length"'],
    ['<NPopover :keep-alive-on-hover="false" :delay="50">', `<div v-if="native" class="native-subtitle" :title="native.subtitle">
        <img v-if="native.rank" :src="RANKED_MEDAL_MAP[native.rank.tier]" alt="" />
        <span>{{ native.subtitle }}</span>
      </div>
      <NPopover v-else :keep-alive-on-hover="false" :delay="50">`],
    ['@click.stop="() => navigateToSummonerByPuuid(puuid)"', '@click.stop="native ? native.open() : navigateToSummonerByPuuid(puuid)"'],
    ['@click="() => navigateToSummonerByPuuid(puuid)"', '@click="native ? native.open() : navigateToSummonerByPuuid(puuid)"']
  ])
  transforms.set(base + 'PlayerInfoCardStats.vue', [
    props,
    ['() => ongoingGame.value.analysis?.players[puuid]', '() => native ? native.analysis : ongoingGame.value.analysis?.players[puuid]'],
    ['<div class="mb-1 flex items-center">', '<div class="mb-1 flex items-center" :class="{ \'native-stats\': native }">'],
    ["v-if=\"queueType === 'CHERRY'\"", "v-if=\"!native && queueType === 'CHERRY'\""],
    ...['kills', 'deaths', 'assists'].map(stat => [
      `(analysis.summary.${stat} / analysis.count || 1)`,
      `(analysis.summary.${stat} / analysis.count || (native ? 0 : 1))`
    ]),
    ['{{ analysis.summary.avgKda.toFixed(2) }}','<span v-if="native" class="text-[10px] font-normal">KDA </span>{{ analysis.summary.avgKda.toFixed(2) }}'],
    ['(KDA CV: {{ analysis.summary.kdaCv.toFixed(2) }})','<span v-if="analysis.summary.kdaCv >= 0">(KDA CV: {{ analysis.summary.kdaCv.toFixed(2) }})</span>']
  ])
  transforms.set(base + 'PlayerInfoCardChampionUsage.vue', [
    props,
    ['<div v-if="championUsage.length"', '<div v-if="championUsage.length" :class="{ \'native-usage\': native }"'],
    ['const championUsage = computed(() => {', `const championUsage = computed(() => {
  if (native) return native.usage`],
    ['() => !isStandaloneOngoingGameWindow.value', '() => !native && !isStandaloneOngoingGameWindow.value'],
    ['@click.stop="() => collectByChampion(c.id)"', `@click.stop="native ? native.byChampion(c.id) : collectByChampion(c.id)"
          :role="native ? 'button' : undefined" :tabindex="native ? 0 : undefined"
          :aria-label="native ? resources.champions.name(c.id) : undefined"
          @keydown.enter.prevent="native?.byChampion(c.id)" @keydown.space.prevent="native?.byChampion(c.id)"`],
    ['<ChampionAnalysisContent', `<span v-if="native" class="text-xs">
          <b>{{ resources.champions.name(c.id) }}</b>
          <template v-if="c.recent"> · {{ c.recent.wins }} {{ native.english ? 'W' : '胜' }}
            {{ c.recent.count - c.recent.wins }} {{ native.english ? 'L' : '负' }}
            · {{ (c.recent.winRate * 100).toFixed(0) }}% · KDA {{ c.recent.avgKda.toFixed(2) }}
          </template>
          <ChampionMasteryContent v-if="c.mastery" :mastery="c.mastery" />
        </span>
        <ChampionAnalysisContent`],
    ['v-if="c.analysis"', 'v-else-if="c.analysis"'],
    ['c.analysis\n                ?', "native ? (c.recent ? (c.recent.wins * 2 >= c.recent.count ? '#2368ca' : '#c94f4f') : undefined) : c.analysis\n                ?"]
  ])
  transforms.set(base + 'PlayerInfoCardMatchHistory.vue', [
    props,
    ['<div class="relative mt-1 flex h-0 flex-1 flex-col gap-0.5">',
      '<div class="relative mt-1 flex h-0 flex-1 flex-col gap-0.5" :class="{ \'native-history\': native }" :style="native ? { flex: \'none\', height: Math.min(5, native.games.length) * 36 + \'px\' } : undefined">'],
    ['const matches = computed(() => {', `const matches = computed(() => {
  if (native) return native.games.map((game, index) => ({
    row: index,
    basicInfo: { gameCreation: game.startedAt, gameMode: game.gameMode },
    participant: { ...game, winResult: game.win ? 'win' : 'loss' }
  }))`],
    ['key-field="gameId"', `:key-field="native ? 'row' : 'gameId'"
      :data-history-size="native?.games.length"
      :scrollbar-props="native ? { trigger: 'none' } : undefined"`],
    [':key="item.gameId"', `:key="native ? item.row : item.gameId"
          :data-recent="native ? item.row : undefined"
          :aria-label="native ? '#' + (item.row+1) + ' ' + gameLabel(item.basicInfo.gameMode, native.english) + ' ' + dayjs(item.basicInfo.gameCreation).format('MM-DD HH:mm') + ' ' + getWinResultText(item) + ' ' + [item.participant.kills,item.participant.deaths,item.participant.assists].join(' / ') : undefined"
          :role="native ? 'button' : undefined" :tabindex="native ? 0 : undefined"
          @keydown.enter.prevent="native?.preview(native.games[item.row])"
          @keydown.space.prevent="native?.preview(native.games[item.row])"`],
    ['previewGame({', 'native ? native.preview(native.games[item.row]) : previewGame({'],
    ['{{ resources.queues.name(item.basicInfo.queueId) }}',
      '{{ native ? gameLabel(item.basicInfo.gameMode, native.english) : resources.queues.name(item.basicInfo.queueId) }}']
  ])
}
