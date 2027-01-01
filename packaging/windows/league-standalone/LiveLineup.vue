<template>
  <div class="live-lineup" :class="{ 'board-mode': boardMode }">
    <main>
      <header>
        <h1>{{ english ? 'Live match' : '对局' }}</h1>
        <nav>
          <button type="button" class="recent-tab" :aria-pressed="!boardMode" @click="showHistory">
            {{ english ? 'ARAM history' : '大乱斗近况' }}
          </button>
          <button type="button" class="read-board" v-if="selfId && gameId"
            :aria-pressed="boardMode" @click="showBoard">{{ english ? 'Scoreboard' : '本局记分板' }}</button>
        </nav>
        <div class="actions">
          <time v-if="boardMode && updatedAt">{{ updatedAt }}</time>
          <button v-if="boardMode" type="button" :disabled="busyBoard" @click="readBoard">
            <NIcon :component="Renew" />{{ busyBoard ? (english ? 'Loading…' : '读取中…') : (english ? 'Refresh' : '刷新') }}
          </button>
          <button v-if="!boardMode && hasMastery" type="button" class="usage-toggle"
            :aria-pressed="preferMastery" @click="preferMastery = !preferMastery">
            {{ preferMastery ? (english ? 'By mastery' : '按熟练度') : (english ? 'Recently played' : '近期常用') }}
            <NIcon :component="Renew" />
          </button>
          <button type="button" class="roles-toggle" :aria-expanded="rolesOpen" @click="rolesOpen = !rolesOpen">
            {{ english ? 'Roles' : '职业分布' }}
            <NIcon :component="rolesOpen ? ChevronUp : ChevronDown" />
          </button>
        </div>
      </header>
      <section v-if="rolesOpen" class="comparison">
        <h2>{{ english ? 'Role comparison' : '职业分布' }}
          <small>{{ english ? 'Select a role to highlight champions' : '点击职业高亮对应英雄' }}</small>
        </h2>
        <div class="roles">
          <button v-for="row in stats.breakdown" :key="row.role" type="button" :data-role="row.role"
            :aria-pressed="selected === row.role"
            :aria-label="row.label + ' · ' + stats.teams.map((t,i) => t.name + ' ' + value(row.counts[i],i)).join(' · ')"
            @click="selected = selected === row.role ? null : row.role">
            <strong>{{ value(row.counts[0],0) }}</strong>{{ row.label }}<strong>{{ value(row.counts[1],1) }}</strong>
            <span class="bars" aria-hidden="true">
              <i v-for="(count, i) in row.counts" :key="i" :style="{ '--fill': (100 * count / scale) + '%' }"></i>
            </span>
          </button>
        </div>
        <p>{{ english ? 'Multi-role champions count once in each of their roles.' : '多职业英雄会分别计入各项。' }}
          <template v-if="stats.teams.some(t => !t.complete)">{{ english ? 'Only known roles are counted.' : '资料不全时只统计已识别的职业。' }}</template>
        </p>
      </section>
      <p v-if="boardError && boardMode" role="status" class="board-note">
        {{ english ? 'Scores unavailable. Try again after the game loads.' : '暂时无法核对本局记分板，请在游戏加载完成后重试。' }}
        <template v-if="board">{{ english ? 'Showing the previous snapshot.' : '当前保留上次读取的数值。' }}</template>
      </p>
      <OngoingGameTeam v-for="(team, index) in stats.teams" :key="index"
        :team-identifier="index ? 'TEAM-200' : 'TEAM-100'" class="squad" :class="{ enemy: index }">
        <template #heading>
          <h2>{{ team.name }}</h2>
          <span v-if="boardMode && team.kills != null" class="total">{{ team.kills }} {{ english ? 'kills' : '击杀' }}</span>
          <small class="coverage">{{ team.members.length }} {{ english ? 'players' : '人' }}</small>
          <TeamTagsArea v-if="!boardMode && (teamTags[index].stats || teamTags[index].groups.length)"
            class="team-tags" :team-identifier="index ? 'TEAM-200' : 'TEAM-100'" :native="teamTags[index]">
            <template #party="{ group }">
              <div class="party-info">
                <strong>{{ groupLabel(group) }}</strong>
                <div v-for="key in group.players" :key="key" class="party-person">
                  <ChampionIcon :champion-id="cards[key].championId || -1" round :style="{width:'24px',height:'24px'}" />
                  {{ cards[key].name }}
                  <small v-if="cards[key].analysis">{{ cards[key].analysis.count }} {{ english ? 'games' : '场' }} ·
                    {{ Math.round(cards[key].analysis.winLoss.all.winRate * 100) }}%</small>
                </div>
                <p v-if="group.kind === 'win-rate-team'">{{ english ? 'One member at 90%+ over 13+ games, others average 4+ consecutive wins.' :
                  '一名成员至少打过 13 场，胜率达 90% 以上。其余成员平均连胜至少 4 场。' }}</p>
                <p v-else-if="group.kind === 'loss-rate-team'">{{ english ? 'Every member at 25% or below over at least two games.' :
                  '每名成员至少有 2 场记录，胜率均不超过 25%。' }}</p>
              </div>
            </template>
          </TeamTagsArea>
          <small v-if="!boardMode && teamTags[index].stats" class="sample-size">
            {{ english ? 'Sample' : '已统计' }} {{ teamTags[index].stats.players }}/{{ team.members.length }}
          </small>
          <template v-if="!boardMode && gameId && selfId && team.members.length && !streamer">
            <button type="button" class="team-read" v-if="loadingSide === index" @click="stopQueue">
              {{ english ? 'Stop loading' : '停止加载' }}
            </button>
            <button type="button" v-else-if="teamHistory[index].pending.length"
              class="team-read" :disabled="!!loadingKey" @click="readMembers(teamHistory[index].pending, index)">
              <NIcon :component="teamHistory[index].retry ? Renew : ChartLine" />
              {{ teamHistory[index].retry ? (english ? 'Retry history' : '重试未读战绩') : (english ? 'Load team history' : '加载本队战绩') }}
              <span v-if="teamHistory[index].retry">({{ teamHistory[index].pending.length }})</span>
            </button>
            <small class="ready" v-else-if="teamHistory[index].scrollable">{{ english ? 'Scroll for more games' : '卡片内滚动查看更多' }}</small>
          </template>
        </template>
        <PlayerInfoCard v-for="member in team.members" :key="member.key" :puuid="member.key"
          :native="cards[member.key]" class="member" :data-slot="member.key"
          :class="{ matched: selected && member.roles.includes(selected), mine: member.self, grouped: cards[member.key].group,
            filled: cards[member.key].analysis }">
          <template #actions>
            <b v-if="member.self" class="self">{{ english ? 'You' : '本人' }}</b>
            <button v-if="cards[member.key].analysis" type="button" class="card-report"
              @click="openReport(member.key)">{{ english ? 'Stats' : '分析' }}</button>
            <button v-if="canRead(member) && !boardMode" type="button" class="card-read"
              :disabled="!!loadingKey" :aria-label="readLabel(member)" :title="readLabel(member)"
              @click="readMembers([member])">
              <NIcon :component="profiles[member.key] ? Renew : ChartLine" />
            </button>
          </template>
          <template #context>
            <p v-if="cards[member.key].analysis && failed[member.key]" role="status">
              {{ english ? 'Refresh failed · showing previous games' : '刷新失败，保留上次记录' }}
            </p>
            <small v-else-if="!boardMode && profiles[member.key]?.historyStatus === 'short'" class="history-short">
              {{ english ? 'Last 20 games checked' : '仅查询了最近 20 场' }}
            </small>
            <div v-if="member.spells.length || cards[member.key].name !== member.name || cards[member.key].rank || (boardMode && member.score)" class="context-line">
              <span v-if="cards[member.key].name !== member.name">{{ member.name }}</span>
              <span class="roles-label" v-if="cards[member.key].rank">{{ roleText(member) }}</span>
              <span v-if="boardMode && member.score" class="level">Lv. {{ member.score.level }}</span>
              <div v-if="member.spells.length" class="spells">
                <span v-for="(spell, i) in gear(member.spells, 'spells')" :key="i" :title="spell.alt">
                  <LcuImage v-bind="spell" />
                </span>
              </div>
            </div>
            <div class="personal-line" v-if="!boardMode && profiles[member.key]">
              <NPopover v-if="profiles[member.key].mastery?.length" :delay="100">
                <template #trigger>
                  <button class="mastery-open" type="button" @click.stop="masteryKey = member.key">
                    {{ english ? 'Mastery' : '熟练度' }}
                    <b v-if="cards[member.key].currentMastery">{{ cards[member.key].currentMastery.championLevel }}{{ english ? '' : ' 级' }}</b>
                    <span aria-hidden="true">›</span>
                  </button>
                </template>
                <b>{{ member.name }}</b>
                <ChampionMasteryContent v-if="cards[member.key].currentMastery" :mastery="cards[member.key].currentMastery" />
                <p v-else>{{ english ? 'No mastery for this champion' : '当前英雄暂无熟练度记录' }}</p>
              </NPopover>
              <span v-else>{{ profiles[member.key].mastery ? (english ? 'No mastery' : '暂无熟练度') : (english ? 'Mastery unavailable' : '熟练度暂不可用') }}</span>
              <PlayerNote v-if="!streamer && !member.self && profiles[member.key].note !== undefined"
                :key="profiles[member.key].ticket" :name="cards[member.key].name" :english="english"
                :note="profiles[member.key].note" :save="text => saveNote(member.key, text)" />
            </div>
          </template>
          <template #met>
            <NPopover v-if="cards[member.key].analysis?.met.rows.length" :delay="50" :keep-alive-on-hover="true">
              <template #trigger>
                <span class="met-tag">{{ encounterLabel(cards[member.key]) }}</span>
              </template>
              <div class="met-info">
                <strong>{{ english ? 'Shared ARAM games' : '大乱斗相遇记录' }}</strong>
                <span v-if="cards[member.key].analysis">
                  {{ english ? 'Allies' : '同队' }} {{ cards[member.key].analysis.met.ally }} ·
                  {{ english ? 'Opponents' : '对手' }} {{ cards[member.key].analysis.met.enemy }}
                </span>
                <table>
                  <thead><tr>
                    <th>{{ english ? 'Date' : '日期' }}</th><th>{{ english ? 'Side' : '关系' }}</th>
                    <th>{{ english ? 'You' : '本人' }}</th><th>{{ cards[member.key].name }}</th>
                  </tr></thead>
                  <tbody>
                    <tr v-for="row in encounters(cards[member.key])" :key="row.mine.startedAt">
                      <td>{{ new Date(row.mine.startedAt).toLocaleString(english ? 'en-GB' : 'zh-CN', {month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit'}) }}</td>
                      <td>{{ row.ally ? (english ? 'Ally' : '队友') : (english ? 'Opponent' : '对手') }}</td>
                      <td v-for="(g, i) in [row.mine, row.other]" :key="i">
                        <ChampionIcon :champion-id="g.championId" :style="{width:'21px',height:'21px',verticalAlign:'middle'}" />
                        {{ kda(g) }} {{ g.win ? (english ? 'W' : '胜') : (english ? 'L' : '负') }}
                      </td>
                    </tr>
                  </tbody>
                </table>
              </div>
            </NPopover>
          </template>
          <template #status>
            <template v-if="boardMode">
              <template v-if="member.score">
                <dl class="score">
                  <div v-for="(label, key) in columns" :key="key">
                    <dt>{{ label[english ? 1 : 0] }}</dt>
                    <dd>{{ member.score[key] }}</dd>
                  </div>
                </dl>
                <div class="equipment" :aria-label="english ? 'Items' : '装备'">
                  <span v-for="(item, i) in gear(member.score.items, 'items')" :key="i" :title="item.alt">
                    <LcuImage v-bind="item" />
                  </span>
                  <small v-if="!member.score.items.length">{{ english ? 'No items' : '暂无装备' }}</small>
                </div>
              </template>
              <small v-else-if="board" class="missing">{{ english ? 'Score not matched' : '记分板未匹配' }}</small>
            </template>
            <p v-else-if="loadingKey === member.key" role="status">{{ english ? 'Loading…' : '正在读取战绩…' }}</p>
            <p v-else-if="failed[member.key]" role="status">{{ historyError(member.key) }}</p>
            <p v-else-if="profiles[member.key]">{{ english ? 'No recent ARAM games' : '近期没有大乱斗记录' }}</p>
          </template>
        </PlayerInfoCard>
        <p v-if="!team.members.length" role="status">{{ english ? 'Waiting for roster' : '正在等待客户端同步阵容' }}</p>
      </OngoingGameTeam>
      <p v-if="!boardMode && !streamer && selfId && !Object.keys(profiles).length" class="hint">
        {{ english ? 'Select a champion to load one player’s history. Only public records are available.' :
        '点击英雄头像查看个人近况。其他玩家仅显示可核实的公开战绩。' }}
      </p>
      <NModal :show="!!report" @update:show="visible => { if (!visible) closeReport() }" preset="card"
        class="live-detail" :style="{ width: sheet ? '780px' : '592px', maxWidth: '94vw' }" :title="report?.name">
        <section v-if="report && player" class="player-report">
          <template v-if="!row">
            <div class="report-tools">
              <strong>{{ english ? 'Last ' : '近 ' }}{{ player.count }}{{ english ? ' games' : ' 场' }} ·
                {{ (player.winLoss.all.winRate * 100).toFixed(0) }}% {{ english ? 'wins' : '胜率' }} · KDA {{ player.summary.avgKda.toFixed(2) }}</strong>
              <button v-if="progress" type="button" @click="stopDetails">{{ english ? 'Stop' : '停止' }} {{ progress }}</button>
              <button v-else-if="ticket && (score?.count ?? 0) < player.count && !batchLoaded" type="button"
                class="report-read" :disabled="!!loadingKey" @click="fetchDetails(false)">
                {{ english ? 'Analyze latest ' + selectable : '深入分析近 ' + selectable + ' 场' }}
              </button>
            </div>
            <TagsArea :puuid="reportKey" :native="{ ...report, expanded: true }" />
            <div v-if="metrics.length" class="report-grid">
              <div v-for="m in metrics" :key="m.key">
                <small>{{ m.label }}</small><strong>{{ m.value }}</strong>
                <small v-if="m.count < player.count">{{ m.count }} {{ english ? 'games' : '场' }}</small>
              </div>
            </div>
            <p v-if="score">{{ english ? 'Akari rates recent performance using KDA, damage, participation and other stats. Games scored' :
              'Akari 根据 KDA、伤害、参团率等评估近期表现。计入评分的场次' }} {{ score.count }}/{{ player.count }}</p>
            <p v-else>{{ english ? 'Scoring requires complete team data.' : '需要完整的双方数据才能计算 Akari 评分。' }}</p>
            <div class="report-tools">
              <strong>{{ english ? 'Match history' : '近期战绩' }} · {{ matches.length }}</strong>
              <select v-model.number="filterId" :aria-label="english ? 'Champion' : '筛选英雄'">
                <option :value="0">{{ english ? 'All champions' : '全部英雄' }}</option>
                <option v-for="c in player.usage" :key="c.id" :value="c.id">
                  {{ championName(c.id) }} · {{ c.count }} {{ english ? 'games' : '场' }} · {{ (c.winRate * 100).toFixed(0) }}% · KDA {{ c.avgKda.toFixed(2) }}
                </option>
              </select>
            </div>
            <div class="report-list">
              <button v-for="{ game, index } in matches" :key="index" type="button" @click="selectGame(index)">
                <ChampionIcon :champion-id="game.championId" class="tiny-icon" />
                <span>{{ championName(game.championId) }}</span>
                <b :style="{ color: game.win ? 'var(--hk-win)' : 'var(--hk-loss)' }">
                  {{ game.win ? (english ? 'Win' : '胜') : (english ? 'Loss' : '负') }}
                </b>
                <span>{{ kda(game) }}</span><small>{{ duration(game.durationSeconds) }}</small>
                <small>{{ new Date(game.startedAt).toLocaleDateString(english ? 'en-US' : 'zh-CN') }}</small>
              </button>
            </div>
          </template>
          <template v-else-if="focus">
            <div class="recap">
              <ChampionIcon :champion-id="row.championId" class="recap-icon" />
              <div>
                <strong>{{ championName(row.championId) }}</strong>
                <span :style="{ color: row.win ? 'var(--hk-win)' : 'var(--hk-loss)' }">
                  {{ row.win ? (english ? 'Victory' : '胜利') : (english ? 'Defeat' : '失败') }}
                </span>
                <p>{{ gameLabel(row.gameMode, english) }} · {{ duration(row.durationSeconds) }}</p>
                <p>{{ new Date(row.startedAt).toLocaleString(english ? 'en-US' : 'zh-CN') }}</p>
              </div>
              <strong class="line-kda">{{ kda(row) }}</strong>
              <strong v-if="sheet?.performance?.akariScore">{{ english ? 'Akari match score' : '本场 Akari 评分' }} {{ sheet.performance.akariScore.total.toFixed(2) }}</strong>
            </div>
            <div class="report-grid">
              <div v-for="stat in matchStats" :key="stat.field">
                <small>{{ english ? stat.en : stat.cn }}</small><strong>{{ formatStat(focus[stat.field]) }}</strong>
              </div>
            </div>
            <template v-for="kind in gearTypes" :key="kind.field">
              <div v-if="focus[kind.field]" class="gear-row">
                <small>{{ english ? kind.en : kind.cn }}</small>
                <span v-for="(item, i) in gear(focus[kind.field], kind.field)" :key="i">
                  <LcuImage v-if="item.src || item.fallbackKind" v-bind="item" class="tiny-icon" />{{ item.alt }}
                </span>
              </div>
            </template>
            <div class="report-tools">
              <button type="button" @click="selectGame(-1)">{{ english ? 'Player stats' : '个人分析' }}</button>
              <button type="button" v-if="!sheet && ticket" class="show-detail" :disabled="!!loadingKey || !!progress" @click="fetchDetails(true)">
                {{ progress ? (english ? 'Loading…' : '正在读取…') : (english ? 'View both teams' : '查看双方阵容') }}
              </button>
            </div>
            <div v-if="sheet" class="detail-teams">
              <table v-for="(team, side) in sheet.teams" :key="side">
                <thead><tr><th>{{ side === sheet.local[0] ? (english ? 'Allies' : '该玩家队伍') : (english ? 'Enemies' : '对手') }}</th>
                  <th>K / D / A</th><th>{{ english ? 'Damage' : '伤害' }}</th>
                  <th>{{ english ? 'Taken' : '承伤' }}</th><th>{{ english ? 'Gold' : '经济' }}</th><th>{{ english ? 'Items' : '装备' }}</th>
                </tr></thead>
                <tbody><tr v-for="(r, slot) in team" :key="slot" :class="{ focus: side === sheet.local[0] && slot === sheet.local[1] }">
                  <td><div><ChampionIcon :champion-id="r.championId" class="tiny-icon" />{{ championName(r.championId) }}</div></td>
                  <td>{{ r.kills ?? '—' }} / {{ r.deaths ?? '—' }} / {{ r.assists ?? '—' }}</td>
                  <td>{{ formatStat(r.damage) }}</td><td>{{ formatStat(r.taken) }}</td><td>{{ formatStat(r.gold) }}</td>
                  <td><div><span v-for="(item, i) in gear(r.items, 'items')" :key="i" :title="item.alt">
                    <LcuImage v-bind="item" class="tiny-icon" />
                  </span></div></td>
                </tr></tbody>
              </table>
            </div>
          </template>
          <p v-if="readError" role="status">{{ english ? 'Could not verify the match. Previous results retained.' : '该场数据暂时无法核实，已保留已有分析。' }}</p>
        </section>
      </NModal>
      <ChampionMasteryModal :show="!!masteryKey" puuid="" :rows="profiles[masteryKey]?.mastery ?? []"
        :player-name="cards[masteryKey]?.name" @update:show="show => { if (!show) masteryKey = '' }" />
    </main>
  </div>
</template>

<script setup lang="ts">
import { computed, onActivated, onDeactivated, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { ChevronUp, ChevronDown, Renew, ChartLine } from '@vicons/carbon'
import { useAppCommonStore } from '@renderer-shared/shards/app-common/store'
import TeamTagsArea from '@renderer-shared/components/ongoing-game-panel/widgets/TeamTagsArea.vue'
import { NIcon, NModal, NPopover } from 'naive-ui'
import OngoingGameTeam from '@renderer-shared/components/ongoing-game-panel/widgets/OngoingGameTeam.vue'
import TagsArea from '@renderer-shared/components/ongoing-game-panel/widgets/player-info-card/player-card-tags/TagsArea.vue'
import PlayerInfoCard from '@renderer-shared/components/ongoing-game-panel/widgets/player-info-card/PlayerInfoCard.vue'
import ChampionIcon from '@renderer-shared/components/widgets/ChampionIcon.vue'
import LcuImage from '@renderer-shared/components/LcuImage.vue'
import { useInstance } from '@renderer-shared/shards'
import { AkariIpcRenderer } from '@renderer-shared/shards/ipc'
import { useLeagueClientStore } from '@renderer-shared/shards/league-client/store'
import PlayerNote from './PlayerNote.vue'
import ChampionMasteryModal from '@main-window/views/player-tabs/components/player-tab/widgets/ChampionMasteryModal.vue'
import { ChampionMasteryContent } from '@renderer-shared/components/champion-analysis'
import { championUsage, analyzeLineup, rankText, roleLabels, gameLabel, displayGroups, teamHistoryState, type LiveAnalysis, type LiveReply, type MatchDetail, type MatchRow, type LiveCard, type RecentGame, type NativeLineup, type Role, type Board, type LiveSelf } from './lineup'

const props = defineProps<{ lineup: NativeLineup; english: boolean }>()
const client = useLeagueClientStore()
const ipc = useInstance(AkariIpcRenderer)
const selected = ref<Role | null>(null)
const board = shallowRef<Board>()
const app = useAppCommonStore()
const streamer = computed(() => app.settings.streamerMode)
const profiles = shallowRef<Record<string, LiveSelf>>({})
const masteryKey = ref('')
const preferMastery = ref(false)
const hasMastery = computed(() => Object.values(profiles.value).some(p => p.mastery?.length))
const analysis = shallowRef<LiveAnalysis>()
const groups = computed(() => streamer.value ? [] : displayGroups(analysis.value, props.lineup))
const failed = ref<Record<string, boolean>>({})
const loadingKey = ref('')
const loadingSide = ref<number>()
const reportKey = ref('')
const filterId = ref(0)
const rowIndex = ref(-1)
const detailCache = shallowRef(new Map<string, MatchDetail>())
const progress = ref('')
const readError = ref(false)
let detailEpoch = 0
const busyBoard = ref(false)
const boardError = ref(false)
const updatedAt = ref('')
const boardMode = ref(false)
const rolesOpen = ref(false)
const columns = { kills: ['击杀','K'], deaths: ['死亡','D'], assists: ['助攻','A'], cs: ['补刀','CS'] }
const stats = computed(() => analyzeLineup(props.lineup, client.gameData.champions, props.english, board.value))
const teamHistory = computed(() => stats.value.teams.map(team =>
  teamHistoryState(team.members, profiles.value, failed.value)))
const scale = computed(() => Math.max(1, ...stats.value.teams.map(t => t.members.length)))
const selfId = computed(() => {
  const local = props.lineup.local
  return local ? props.lineup.teams[local[0]][local[1]] : null
})
const gameId = computed(() => {
  const id = client.gameflow.session?.gameData?.gameId
  return id && Number.isSafeInteger(id) && id > 0 ? id : null
})

function value(count: number, index: number) {
  return stats.value.teams[index].covered ? count : '—'
}
function championName(id: number) {
  return client.gameData.champions[id]?.name || '#' + id
}

// Sampling can replace the session object even if the roster has not changed.
// Bind reads to the actual match and discard late completions on hide or navigation.
let revision = 0
let active = true
function cancelPending() {
  ++revision
  masteryKey.value = ''
  busyBoard.value = false
  stopQueue()
  closeReport()
}
watch(() => {
  const auth = client.auth as (NonNullable<typeof client.auth> & { processCreationTime?: string }) | null
  return JSON.stringify([auth?.pid, auth?.processCreationTime, client.summoner.me?.puuid,
    streamer.value, gameId.value, props.lineup.local, props.lineup.teams, props.lineup.parties])
}, () => {
  cancelPending()
  board.value = undefined
  detailCache.value.clear()
  profiles.value = {}
  analysis.value = undefined
  failed.value = {}
  updatedAt.value = ''
  boardError.value = boardMode.value = false
  selected.value = null
})
function visibilityChanged() {
  if (document.hidden) cancelPending()
}
document.addEventListener('visibilitychange', visibilityChanged)
onActivated(() => { active = true })
onDeactivated(() => { active = false; cancelPending() })
onScopeDispose(() => {
  active = false
  cancelPending()
  document.removeEventListener('visibilitychange', visibilityChanged)
})

async function readBoard() {
  if (!active || document.hidden || busyBoard.value || !selfId.value || !gameId.value) return
  const request = revision
  busyBoard.value = true
  boardError.value = false
  try {
    const result = await ipc.call<Board>('league-live-main', 'readBoard', gameId.value)
    if (revision !== request) return
    board.value = result
    updatedAt.value = new Date().toTimeString().slice(0, 8)
  } catch {
    if (revision === request) boardError.value = true
  } finally {
    if (revision === request) busyBoard.value = false
  }
}

type Member = ReturnType<typeof analyzeLineup>['teams'][number]['members'][number]
function roleText(member: Member) {
  return member.roles.map(r => roleLabels[r][props.english ? 1 : 0]).join(' / ')
}
function duration(seconds: number) {
  return Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0')
}
function canRead(member: Member) {
  return !!(gameId.value && selfId.value && member.id && (member.self || !streamer.value))
}
function readLabel(member: Member) {
  if (failed.value[member.key]) return props.english ? 'Retry ' + member.name + ' history' : '重试读取' + member.name + '的战绩'
  const loaded = profiles.value[member.key]
  const verb = loaded ? (props.english ? 'Refresh' : '刷新') : (props.english ? 'Load' : '查看')
  return verb + ' ' + member.name + (props.english ? ' history' : ' 战绩')
}
function historyError(key: string) {
  const en = props.english
  switch (profiles.value[key]?.historyStatus) {
    case 'timeout': return en ? 'History timed out. Retry.' : '战绩读取超时，请重试'
    case 'busy': return en ? 'History service busy. Try later.' : '战绩服务繁忙，请稍后重试'
    case 'limited': return en ? 'Too many requests. Try later.' : '请求过于频繁，请稍后重试'
    case 'unverified': return en ? 'Could not verify match data' : '战绩数据暂时无法核实'
    default: return en ? 'History unavailable. Try later.' : '战绩暂不可用，请稍后重试'
  }
}
function showBoard() {
  if (boardMode.value) return
  stopQueue()
  boardMode.value = true
  if (!board.value) void readBoard()
}
function showHistory() {
  boardMode.value = false
}

function groupLabel(group: NonNullable<LiveCard['group']>) {
  const en = props.english
  const source = group.source === 'client'
    ? (en ? 'Client group' : '客户端分组')
    : (en ? 'Inferred party' : '疑似开黑')
  const count = group.together
  return source + ' · ' + (count
    ? (en ? count + ' shared games on the same side' : '近期同队 ' + count + ' 场')
    : (en ? 'No verified shared games yet' : '暂无可核实的共同战绩'))
}
function kda(g: RecentGame) {
  return [g.kills, g.deaths, g.assists].join(' / ')
}
const teamTags = computed(() => stats.value.teams.map(team => ({
  english: props.english,
  stats: analysis.value?.teams[team.side] ?? null,
  groups: groups.value.filter(group => group.players.every(key => team.members.some(m => m.key === key)))
})))
const myGames = computed(() => {
  const own = props.lineup.local
  return own ? profiles.value[own.join('/')]?.recentAram ?? [] : []
})
function encounterLabel(card: LiveCard) {
  const last = card.analysis?.met.rows[0]
  if (last && last.mine === 0 && last.other === 0) {
    if (last.ally) return props.english ? 'Last ARAM ally' : '上局队友'
    return props.english ? 'Last ARAM opponent' : '上局对手'
  }
  return props.english ? 'Met before' : '遇到过'
}
function encounters(card: LiveCard) {
  return (card.analysis?.met.rows ?? []).map(row => ({
    mine: myGames.value[row.mine], other: card.games[row.other], ally: row.ally
  })).filter(row => row.mine && row.other)
}

const cards = computed(() => {
  const result: Record<string, LiveCard> = {}
  for (const member of stats.value.teams.flatMap(t => t.members)) {
    const data = profiles.value[member.key]
    const me = member.self ? client.summoner.me : null
    const name = (!streamer.value && (me?.gameName || data?.gameName)) || member.name
    const games = boardMode.value ? [] : data?.recentAram || []
    const rank = boardMode.value ? null : data?.ranked ?? null
    const group = boardMode.value ? undefined : groups.value.find(g => g.players.includes(member.key))
    const player = games.length ? analysis.value?.players[member.key] ?? null : null
    result[member.key] = {
      currentMastery: data?.mastery?.find(r => r.championId === member.id),
      usage: boardMode.value ? [] : championUsage(player?.usage ?? [], data?.mastery, preferMastery.value),
      championId: member.id, name, english: props.english, rank,
      level: data?.summonerLevel ?? me?.summonerLevel,
      subtitle: rank ? rankText(rank, props.english) : roleText(member) || '—',
      games, analysis: player,
      group, groupNote: group && groupLabel(group),
      preview: game => openReport(member.key, games.indexOf(game)),
      byChampion: id => {
        if (games.some(g => g.championId === id)) openReport(member.key, -1, id)
        else if (data?.mastery?.length) masteryKey.value = member.key
      },
      open: () => {
        if (boardMode.value) showHistory()
        if (!canRead(member)) return
        if (data?.recentAram?.length) openReport(member.key)
        else if (!data || !data.recentAram) void readMembers([member])
      }
    }
  }
  return result
})

// One explicit team action runs one card at a time. In-flight reads may
// finish after hiding the page, but never populate a different match.
let queue = 0
function stopQueue() {
  ++queue
  loadingKey.value = ''
  loadingSide.value = undefined
}
async function readMembers(members: Member[], side?: number) {
  if (loadingKey.value || !active || document.hidden || boardMode.value) return
  const token = ++queue
  loadingSide.value = side
  try {
    for (const member of members) {
      if (token !== queue || document.hidden || !active) break
      if (!canRead(member)) continue
      const key = member.key
      loadingKey.value = key
      try {
        const tickets = activeTickets()
        const { analysis: next, ...info } = member.self
          ? await ipc.call<LiveReply>('league-live-main', 'readSelf', gameId.value, member.id, tickets)
          : await ipc.call<LiveReply>('league-live-main', 'readPlayer', gameId.value, member.side, member.slot, member.id, tickets)
        if (token !== queue) return
        if (!info.recentAram && profiles.value[key]?.recentAram?.length) {
          // Keep the acknowledged ticket and its analysis if a refresh fails.
          failed.value[key] = true
          continue
        }
        if (info.ticket && next) {
          profiles.value = { ...profiles.value, [key]: info }
          analysis.value = next
        } else if ((info.ranked || info.mastery) && !profiles.value[key]) {
          profiles.value = { ...profiles.value, [key]: info }
        }
        failed.value[key] = info.recentAram == null
      } catch {
        if (token === queue) failed.value[key] = true
      }
    }
  } finally {
    if (token === queue) {
      loadingKey.value = ''
      loadingSide.value = undefined
    }
  }
}

async function saveNote(key: string, text: string | null) {
  const info = profiles.value[key]
  const game = gameId.value
  if (streamer.value || !game || !info?.ticket || info.note === undefined) throw new Error('Invalid card')
  const result = await ipc.call<{note: string | null}>('league-live-main', 'saveNote', game, info.ticket, text, activeTickets())
  if (gameId.value === game && profiles.value[key] === info) {
    profiles.value = { ...profiles.value, [key]: { ...info, note: result.note } }
  }
}

// Keep only a bounded set of anonymous details. Player summaries are maintained
// by Rust, so evicting old scoreboards doesn't change the score.
const report = computed(() => cards.value[reportKey.value])
const player = computed(() => report.value?.analysis)
const matches = computed(() => (report.value?.games ?? []).map((game, index) => ({ game, index }))
  .filter(row => !filterId.value || row.game.championId === filterId.value))
const row = computed(() => report.value?.games[rowIndex.value])
const ticket = computed(() => profiles.value[reportKey.value]?.ticket)
const sheet = computed(() => detailCache.value.get(ticket.value + '/' + rowIndex.value))
const focus = computed(() => {
  const d = sheet.value
  return d ? { ...row.value, ...d.teams[d.local[0]][d.local[1]] } : row.value
})
const score = computed(() => player.value?.performance?.akariScore)
const selectable = computed(() => Math.min(20, report.value?.games.length ?? 0))
const batchLoaded = computed(() => report.value?.games.slice(0, selectable.value)
  .every((_, i) => detailCache.value.has(ticket.value + '/' + i)))
const matchStats = [
  { field: 'level', cn: '等级', en: 'Level' }, { field: 'damage', cn: '对英雄伤害', en: 'Damage' },
  { field: 'taken', cn: '承受伤害', en: 'Taken' }, { field: 'gold', cn: '金币', en: 'Gold' },
  { field: 'cs', cn: '补刀', en: 'CS' }
] as const
const gearTypes = [
  { field: 'spells', cn: '召唤师技能', en: 'Spells' }, { field: 'augments', cn: '本局强化', en: 'Augments' },
  { field: 'items', cn: '最终装备', en: 'Items' }
] as const
const labels = [
  ['avgKillParticipation', '参团率', 'Participation'],
  ['avgChampionDamagePerMinute', '每分钟伤害', 'Damage / min'],
  ['avgCs', '场均补刀', 'CS / game'],
  ['avgTowerDamagePercentageOfTeam', '推塔伤害占比', 'Turret damage share'],
  ['avgPings', '场均信号', 'Pings']
]
const metrics = computed(() => labels.flatMap(([key, cn, en]) => {
  const m = player.value?.performance?.summary[key]
  if (!m) return []
  return [{ key, label: props.english ? en : cn, count: m.count,
    value: key === 'avgKillParticipation' || key.endsWith('OfTeam') ? (m.value * 100).toFixed(1) + '%' : m.value.toFixed(1) }]
}))
function gear(ids: MatchRow['items'], field: 'items' | 'spells' | 'augments') {
  return (ids ?? []).filter((id): id is number => id != null && id > 0).map(id => {
    if (field === 'augments') {
      const a = id >= 1001 && id <= 3000 ? client.gameData.augments[id] : undefined
      const path = a?.id === id ? a.augmentSmallIconPath : undefined
      return { alt: a?.id === id && a.nameTRA || '#' + id, src: localArtPath(path) }
    }
    const entry = client.gameData[field === 'items' ? 'items' : 'summonerSpells'][id]
    const fallbackKind = field === 'items' ? 'item' : 'spell'
    const name = entry?.name
    return { alt: name || '#' + id, src: localArtPath(entry?.iconPath), fallbackKind, fallbackId: id,
      'data-short': name ? name.slice(0, field === 'items' ? 2 : 1) : String(id) } as const
  })
}

// Client catalogs may omit the leading slash. Keep the asset filename's case.
function localArtPath(path?: string) {
  const relative = path?.match(/^\/?lol-game-data\/assets\/(.+)$/i)?.[1]
  return relative ? '/lol-game-data/assets/' + relative : undefined
}
function formatStat(n?: number) { return n == null ? '—' : n.toLocaleString(props.english ? 'en-US' : 'zh-CN') }
function activeTickets() { return Object.values(profiles.value).flatMap(p => p.ticket ? [p.ticket] : []) }
function stopDetails() {
  ++detailEpoch
  progress.value = ''
}
function selectGame(index: number) {
  stopDetails()
  rowIndex.value = index
  readError.value = false
}
function closeReport() {
  selectGame(-1)
  reportKey.value = ''
}
function openReport(key: string, index = -1, champion = 0) {
  reportKey.value = key
  filterId.value = champion
  selectGame(index)
}
async function fetchDetails(single: boolean) {
  const id = ticket.value
  if (!id || !gameId.value || document.hidden || !active || loadingKey.value || progress.value) return
  const epoch = ++detailEpoch
  readError.value = false
  const indices = single ? [rowIndex.value] : Array.from({ length: selectable.value }, (_, i) => i)
  try {
    for (const [i, index] of indices.entries()) {
      if (epoch !== detailEpoch || !active || document.hidden || ticket.value !== id) return
      const key = id + '/' + index
      if (detailCache.value.has(key)) continue
      progress.value = (i + 1) + '/' + indices.length
      const result = await ipc.call<{ detail: MatchDetail; analysis: LiveAnalysis }>(
        'league-live-main', 'readDetail', gameId.value, id, index, activeTickets())
      if (epoch !== detailEpoch || ticket.value !== id || document.hidden || !active) return
      const next = new Map(detailCache.value)
      if (next.size >= 20) next.delete(next.keys().next().value!)
      next.set(key, result.detail)
      detailCache.value = next
      analysis.value = result.analysis
    }
  } catch {
    if (epoch === detailEpoch) readError.value = true
  } finally {
    if (epoch === detailEpoch) progress.value = ''
  }
}
</script>

<style scoped>
.live-lineup { height: 100%; overflow: auto; color: var(--hk-ink); container-type: inline-size; font-variant-numeric: tabular-nums; }
main { max-width: 1390px; margin: auto; padding: 12px 16px; }
header, nav, .actions, .context-line, .spells, h2, .equipment, button, .recap { display: flex; align-items: center; gap: 7px; }
header, .actions, .comparison h2 { flex-wrap: wrap; }
header { gap: 16px; }
.actions, .team-read, .ready { margin-left: auto; }
h1, h2, p, dd, dl { margin: 0; }
h1 { font-size: 21px; font-weight: 700; }
h2 { font-size: 16px; font-weight: 650; line-height: 22px; }
small, time, p, dt { color: var(--hk-muted); font-size: 12px; }
button { color: var(--hk-ink); font-size: 13px; font-weight: 550; padding: 5px 10px; border-radius: 9px; border: 0; background: transparent; cursor: pointer; }
nav { background: var(--hk-hover); padding: 3px; border-radius: 12px; gap: 2px; }
nav button { color: var(--hk-muted); }
button:hover, button[aria-pressed=true], .actions button { background: var(--hk-tint); color: var(--hk-action); }
nav button[aria-pressed=true] { background: var(--hk-glass), var(--hk-shelf); box-shadow: var(--hk-bevel); }
button:disabled { opacity: .55; cursor: default; }
button:focus-visible, .member :deep([data-recent]:focus-visible) { outline: 2px solid var(--hk-action); outline-offset: -2px; }
.team-read { color: var(--hk-action); background: var(--hk-hover); border-radius: 7px; padding: 3px 8px; font-size: 12px; line-height: 18px; }
.team-read:hover { background: var(--hk-tint); }
.squad { --team: var(--hk-win); --cols: 5; margin-top: 10px; }
.enemy { --team: var(--hk-loss); }
.squad :deep(> div:first-child) { flex-wrap: wrap; align-items: center; row-gap: 4px; }
.team-tags { margin-left: 12px; flex-wrap: wrap; row-gap: 4px; font-variant-numeric: tabular-nums; }
.team-tags :deep([data-party]), .member :deep(.native-tags), .met-tag { cursor: help; }
.sample-size { margin-left: 9px; }
.party-info, .met-info { font-size: 12px; max-width: min(420px, 83vw); }
.party-info { max-width: 260px; }
.party-person { display: flex; align-items: center; gap: 8px; margin-top: 6px; }
.party-person small { margin-left: auto; }
.party-info p { margin-top: 8px; line-height: 1.55; }
.met-info { overflow-x: auto; }
.met-info > span { margin-left: 10px; }
.met-info table { border-collapse: collapse; margin-top: 5px; }
.met-info th, .met-info td { padding: 4px 6px; white-space: nowrap; text-align: left; border-top: 1px solid var(--hk-line); }
.met-info th { max-width: 146px; overflow: hidden; text-overflow: ellipsis; }
.met-tag { background: #5cacea; color: #000; padding: 2px 4px; font-size: 11px; line-height: 11px; border-radius: 2px; }
.squad .member.grouped { border-style: solid; border-width: 1px; padding: 9px; }
.member :deep(.native-tags) { min-height: 15px; gap: 3px; }
.personal-line { display: flex; align-items: center; justify-content: space-between; gap: 4px; flex-wrap: wrap;
  margin-bottom: 4px; font-size: 11px; color: var(--hk-muted); }
.mastery-open { padding: 1px 5px; line-height: 16px; gap: 4px; font-size: 11px; background: var(--hk-tint); color: var(--hk-action); border-radius: 5px; }
.mastery-open:hover { background: var(--hk-hover); }
.actions .usage-toggle[aria-pressed=true] { box-shadow: inset 0 0 0 1px var(--hk-action); }
.member :deep(.native-usage > div) { cursor: pointer; min-width: 0; height: auto; aspect-ratio: 1; }
.member :deep(.native-history) { max-height: var(--list-height, 180px); }
.member :deep([data-history-size]) { overscroll-behavior-y: contain; }
.member :deep([data-recent]) { margin-right: 8px; }
.member :deep([data-recent] > div:nth-child(3) > div) { white-space: nowrap; text-overflow: ellipsis; overflow: hidden; }
.member :deep([data-recent] > div:nth-child(3) > div:last-child) { line-height: 12px; }
.member :deep([data-recent] > div:nth-child(3) > div:last-child span) { margin-left: 1px; }
@media (max-height: 890px) { .live-lineup { --list-height: 144px; } }
@media (max-height: 772px) {
  .live-lineup { --list-height: 108px; }
  main { padding-block: 8px; }
  .squad { margin-top: 8px; }
}
.squad h2, .total { color: var(--team); }
.total, .coverage { margin-left: 9px; }
.coverage, .ready { line-height: 22px; }
.squad :deep(.grid) {
  grid-template-columns: repeat(var(--cols), minmax(0, 1fr)) !important;
  align-items: start; gap: 6px;
}
.squad .member, .comparison {
  background: var(--hk-glass), var(--hk-panel); box-shadow: var(--hk-bevel);
  border: 0; border-radius: 13px;
}
.squad .member {
  width: 100% !important; padding: 10px; min-width: 0;
  background: var(--hk-glass), linear-gradient(140deg,color-mix(in srgb,var(--team) 5%,transparent),transparent 62%), var(--hk-panel);
}
.member :deep(.native-stats > .text-red-700), .member :deep(.native-stats > .dark\:text-red-400) { color: var(--hk-loss); }
.member :deep(.native-stats > .text-green-700) { color: var(--hk-positive); }
.squad .member.mine { box-shadow: inset 0 0 0 1px var(--hk-action), var(--hk-bevel); }
.squad .member.matched, .roles button[aria-pressed=true] {
  background: var(--hk-glass), linear-gradient(var(--hk-tint),var(--hk-tint)), var(--hk-panel);
  box-shadow: inset 0 0 0 2px var(--team,var(--hk-action)), var(--hk-bevel);
}
.self { flex: none; font-size: 11px; line-height: 17px; padding: 0 4px; color: var(--hk-action); border-radius: 5px; background: var(--hk-tint); }
.card-read { padding: 3px; border-radius: 5px; color: var(--hk-muted); font-size: 15px; }
.member :deep(.native-header) { align-items: center; }
.member :deep(.native-subtitle) { display: flex; align-items: center; gap: 4px; color: var(--hk-muted); font-size: 12px; }
.member :deep(.native-subtitle img) { width: 17px; height: 17px; }
.member :deep(.native-subtitle span), .context-line span { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.member :deep(.native-stats) { padding-block: 2px; border-block: 1px solid var(--hk-line); margin-bottom: 5px; }
.member :deep([data-recent]) { padding-inline: 5px; white-space: nowrap; gap: 5px; border-radius: 6px; }
.member :deep([data-recent] > div:nth-child(2)) { margin: 0; flex: none; }
.member :deep([data-recent] > div:nth-child(3)) { margin: 0; flex: 1; min-width: 0; }
.member :deep([data-recent] > div:last-child) { font-weight: 600; font-size: 12px; }
.context-line { font-size: 12px; color: var(--hk-muted); margin: 2px 0; }
.filled .context-line { margin-bottom: 5px; }
.context-line:empty { display: none; }
.context-line > span:first-child { color: var(--hk-ink); font-weight: 550; }
.spells { flex: none; margin-left: auto; gap: 3px; }
.spells span { width: 18px; height: 18px; }
.member p { margin-top: 7px; }
.member :deep(.native-header .text-ellipsis) { min-width: 0; }
.member :deep(.native-header [role="button"]) { flex: none; }
.hint, .board-note { margin-top: 16px; }
.card-report { padding: 2px 4px; color: var(--hk-action); font-size: 11px; }
.member :deep(.native-usage [role=button]) { cursor: pointer; }
.member :deep(.native-usage [role=button]:focus-visible) { outline: 2px solid var(--hk-action); }
.player-report { max-height: min(80vh, calc(100vh - 115px)); overflow: auto; color: var(--hk-ink); font-variant-numeric: tabular-nums; padding-right: 4px; }
.report-tools, .gear-row, .gear-row span, td div { display: flex; align-items: center; gap: 6px; }
.report-tools, .gear-row { flex-wrap: wrap; margin: 10px 0; }
.report-tools { justify-content: space-between; }
.report-tools:first-child { margin-top: 0; }
.report-tools select { border: 1px solid var(--hk-line); padding: 4px 8px; max-width: 100%; background: var(--hk-shelf); color: var(--hk-ink); border-radius: 8px; }
.report-tools option { color: CanvasText; background: Canvas; }
.report-tools button { color: var(--hk-action); background: var(--hk-tint); }
.player-report :deep(.native-tags) { gap: 6px; cursor: help; }
.player-report :deep(.native-tags > div) { font-size: 12px; line-height: 16px; padding-inline: 6px; }
.report-grid { display: grid; grid-template-columns: repeat(auto-fit,minmax(96px,1fr)); gap: 6px; margin: 12px 0; }
.report-grid div { border-radius: 10px; background: var(--hk-hover); padding: 7px 10px; }
.report-grid strong { display: block; font-size: 17px; }
.report-list { max-height: 32vh; overflow: auto; overscroll-behavior: contain; }
.report-list button { width: 100%; display: grid; grid-template-columns: 24px minmax(70px,1fr) 30px 1fr 56px 90px; text-align: left; }
.report-list button:nth-child(odd):not(:hover) { background: var(--hk-hover); }
.gear-row { gap: 8px 12px; font-size: 12px; }
.gear-row small { min-width: 64px; }
.tiny-icon { display: block; width: 23px; height: 23px; border-radius: 5px; }
.detail-teams { overflow-x: auto; }
.detail-teams table { width: 100%; table-layout: fixed; min-width: 628px; margin-top: 10px; font-size: 12px; }
.detail-teams th { text-align: left; color: var(--hk-muted); font-weight: 500; }
.detail-teams :is(th,td) { padding: 4px; border-bottom: 1px solid var(--hk-line); }
.detail-teams tr.focus td { background: var(--hk-tint); }
.detail-teams td div { gap: 3px; flex-wrap: wrap; }
.detail-teams :is(td,th):first-child { width: 21%; }
.detail-teams :is(td,th):last-child { width: 30%; }
.detail-teams .focus { background: var(--hk-tint); color: var(--hk-action); font-weight: 650; }
@media (max-width: 540px) {
  .report-list button { grid-template-columns: 24px 1fr 30px 1fr; }
  .report-list button small { display: none; }
}
.recap { color: var(--hk-ink); gap: 13px; flex-wrap: wrap; }
.recap strong { margin-right: 6px; }
.recap-icon { width: 48px; height: 48px; border-radius: 10px; }
.line-kda { margin-left: auto; font-size: 22px; }
.comparison { margin-top: 10px; padding: 12px; }
.spells span > *, .equipment span > * { width: 100%; height: 100%; border-radius: 5px; display: block; }
.equipment span { width: min(calc((100% - 18px)/7), 28px); aspect-ratio: 1; }
.lcu-image-placeholder[data-short]::before {
  content: attr(data-short); display: grid; place-items: center; height: 100%;
  color: var(--hk-muted); font-size: 10px; overflow: hidden;
}
.score { display: grid; grid-template-columns: repeat(4,1fr); text-align: center; margin: 12px 0; border-block: 1px solid var(--hk-line); padding: 8px 0; }
dd { font-size: 17px; font-weight: 700; line-height: 24px; }
.score > div:last-child { border-left: 1px solid var(--hk-line); }
.equipment { gap: 3px; min-height: 23px; }
.missing { margin-block: auto; padding-top: 10px; text-align: center; }
.comparison h2 { justify-content: space-between; }
.comparison p { margin-top: 8px; }
.roles { display: grid; grid-template-columns: repeat(6,minmax(0,1fr)); gap: 8px; margin-top: 10px; }
.roles button { display: grid; grid-template-columns: auto 1fr auto; text-align: center; gap: 4px; }
.roles strong { font-size: 16px; color: var(--hk-win); }
.roles strong:last-of-type { color: var(--hk-loss); }
.bars { grid-column: 1/-1; display: flex; gap: 3px; }
.bars i { flex: 1; display: flex; background: var(--hk-line); border-radius: 4px; }
.bars i:first-child { justify-content: end; }
.bars i::before { content: ''; width: var(--fill); height: 4px; border-radius: inherit; background: var(--hk-win); }
.bars i + i::before { background: var(--hk-loss); }

@container (max-width: 1110px) {
  .squad .member { padding: 8px; }
  .squad .member.grouped { padding: 7px; }
  .member :deep([data-recent]) { gap: 3px; padding-inline: 3px; }
  .member :deep([data-recent] > div:nth-child(2)) { width: 21px; height: 21px; }
  .member :deep([data-recent] > div:nth-child(3) > div:first-child) { font-size: 11px; }
  .member :deep([data-recent] > div:last-child) { word-spacing: -1px; }
  .member :deep([data-recent] > div:last-child) { font-size: 11px; }
  .roles button { padding-inline: 6px; }
}
@container (max-width: 968px) {
  .squad { --cols: 3; }
  .roles { grid-template-columns: repeat(3,minmax(0,1fr)); }
}
@container (max-width: 660px) {
  .squad { --cols: 2; }
  .roles { grid-template-columns: repeat(2,minmax(0,1fr)); }
  header { gap: 6px; }
  main { padding: 10px; }
}
@container (max-width: 430px) {
  .squad { --cols: 1; }
  .actions { margin-left: 0; }
  .roles { grid-template-columns: 1fr; }
}
</style>
