export type NativeLineup = {
  teams: [Array<number | null>, Array<number | null>]
  local: [number, number] | null
  parties?: string[][]
  spells?: Array<Array<[number, number] | null>>
}
export type BoardRow = {
  level: number; kills: number; deaths: number; assists: number; cs: number; items: number[]
}
export type Board = Array<Array<BoardRow | null>>
type Rank = { tier: string; division: string; lp: number }
export type Mastery = {
  championId: number; championLevel: number; championPoints: number
  championSeasonMilestone?: number; highestGrade?: string; lastPlayTime?: number
  championPointsSinceLastLevel?: number; championPointsUntilNextLevel?: number; tokensEarned?: number
}
export type LiveSelf = {
  mastery: Mastery[] | null
  note?: string | null
  ticket?: number
  gameName?: string
  summonerLevel?: number
  ranked: Rank | null
  recentAram: RecentGame[] | null
  historyStatus?: 'ready' | 'short' | 'timeout' | 'busy' | 'limited' | 'unverified' | 'unavailable'
}

// A verified empty history is complete. Mastery, rank or a note alone is not.
export function teamHistoryState<T extends { key: string; id: number | null }>(
  members: T[], profiles: Record<string, LiveSelf>, failed: Record<string, boolean>
) {
  const pending = members.filter(m => m.id && (profiles[m.key]?.recentAram == null || failed[m.key]))
  return {
    pending,
    retry: pending.length > 0 && pending.every(m => failed[m.key]),
    scrollable: !pending.length && members.some(m => (profiles[m.key]?.recentAram?.length ?? 0) > 5)
  }
}

export type MatchRow = {
  championId: number
  kills?: number; deaths?: number; assists?: number
  level?: number; damage?: number; taken?: number; gold?: number; cs?: number
  items?: Array<number | null>; spells?: Array<number | null>; augments?: Array<number | null>
}
type AkariScore = { total: number; count: number; outstanding: boolean; extraordinary: boolean }
export type MatchDetail = {
  teams: MatchRow[][]
  local: [number, number]
  performance: { akariScore: AkariScore | null; summary: Record<string, number> }
}
export type RecentGame = MatchRow & {
  championId: number; win: boolean; kills: number; deaths: number; assists: number
  gameMode: 'KIWI' | 'ARAM'; startedAt: number; durationSeconds: number
}

// Calculated by the native service from this match's acknowledged cards.
// Slot keys reference the original sides even when we render our team first.
export type PlayerAnalysis = {
  count: number
  winLoss: { all: { wins: number; losses: number; count: number; winRate: number; winningStreak: number; losingStreak: number } }
  summary: { kills: number; deaths: number; assists: number; avgKda: number; kdaCv: number }
  usage: Array<{ id: number; count: number; wins: number; winRate: number; avgKda: number }>
  spells: { flashOnD: number; flashOnF: number }
  performance: {
    count: number
    akariScore: AkariScore | null
    summary: Record<string, { value: number; count: number }>
  }
  highWinRate: boolean
  met: { ally: number; enemy: number; rows: Array<{ mine: number; other: number; ally: boolean }> }
}
export type TeamAnalysis = {
  players: number; games: number; wins: number; avgWinRate: number
  kills: number; deaths: number; assists: number; avgKda: number
}
type Party = {
  players: string[]
  source: 'client' | 'history'
  together: number
  kind: 'win-rate-team' | 'loss-rate-team' | null
}
export type LiveAnalysis = {
  players: Record<string, PlayerAnalysis>
  teams: Array<TeamAnalysis | null>
  groups: Party[]
}
export type LiveReply = LiveSelf & { analysis?: LiveAnalysis }

export function displayGroups(analysis: LiveAnalysis | undefined, lineup: NativeLineup) {
  // Display known groups before the first history request too.
  const groups: Party[] = analysis?.groups ?? (lineup.parties ?? []).map(players => ({
    players, source: 'client', together: 0, kind: null
  }))
  return groups.map((group, i) => ({
    ...group, premadeId: String.fromCharCode(65 + i), puuids: group.players,
    winRateTeamInfo: group.kind ? { type: group.kind } : null
  }))
}

export function gameLabel(mode: RecentGame['gameMode'], english: boolean) {
  if (mode === 'KIWI') return english ? 'Hextech ARAM' : '海克斯大乱斗'
  return english ? 'ARAM' : '极地大乱斗'
}

// Rust supplies both rankings. Keep champions outside the recent sample unscored.
export function championUsage(recent: PlayerAnalysis['usage'], rows: Mastery[] | null | undefined, preferMastery: boolean) {
  if (rows?.length && (preferMastery || !recent.length)) {
    return rows.slice(0, 9).map(mastery => ({
      id: mastery.championId, mastery, recent: recent.find(r => r.id === mastery.championId)
    }))
  }
  return recent.slice(0, 9).map(r => ({
    id: r.id, mastery: rows?.find(m => m.championId === r.id), recent: r
  }))
}

export type LiveCard = {
  usage: ReturnType<typeof championUsage>
  currentMastery?: Mastery
  name: string
  championId: number | null
  level?: number
  rank: Rank | null
  subtitle: string
  analysis: PlayerAnalysis | null
  groupNote?: string
  group?: ReturnType<typeof displayGroups>[number]
  games: RecentGame[]
  english: boolean
  preview: (game: RecentGame) => void
  expanded?: boolean
  byChampion: (id: number) => void
  open: () => void
}
const tiers: Record<string, string> = {
  IRON: '黑铁', BRONZE: '青铜', SILVER: '白银', GOLD: '黄金', PLATINUM: '铂金',
  EMERALD: '翡翠', DIAMOND: '钻石', MASTER: '大师', GRANDMASTER: '宗师', CHALLENGER: '王者',
}
export function rankText(rank: Rank | null, english: boolean) {
  if (!rank) return english ? 'Rank unavailable' : '暂无段位'
  const tier = english ? rank.tier : tiers[rank.tier] || rank.tier
  const lp = rank.lp + (english ? ' LP' : ' 胜点')
  return [tier, rank.division, lp].filter(Boolean).join(' ')
}
export const roleLabels = {
  tank: ['坦克', 'Tank'], fighter: ['战士', 'Fighter'], assassin: ['刺客', 'Assassin'],
  mage: ['法师', 'Mage'], marksman: ['射手', 'Marksman'], support: ['辅助', 'Support']
}
export type Role = keyof typeof roleLabels
const roles = Object.keys(roleLabels) as Role[]
type Catalog = Record<number, { name?: string | null; roles?: string[] | null }>

export function analyzeLineup(lineup: NativeLineup, catalog: Catalog, english: boolean, board?: Board) {
  const ownSide = lineup.local?.[0]
  const sides = ownSide === 1 ? [1, 0] : [0, 1]
  const teams = sides.map((side, index) => {
    const members = lineup.teams[side].map((id, slot) => {
      const entry = id ? catalog[id] : undefined
      const tags = entry?.roles?.map(role => role.toLowerCase()) ?? []
      return {
        key: side + '/' + slot, side, slot,
        id, self: ownSide === side && lineup.local?.[1] === slot,
        spells: lineup.spells?.[side]?.[slot] ?? [],
        score: board?.[side]?.[slot] ?? null,
        name: id ? entry?.name?.trim() || '#' + id : english ? 'Pending' : '等待确认',
        roles: roles.filter(role => tags.includes(role))
      }
    })
    const kills = members.length === 5 && members.every(m => m.score)
      ? members.reduce((sum, m) => sum + m.score!.kills, 0) : null
    const covered = members.filter(m => m.roles.length > 0).length
    const labels = english ? ['Your team', 'Opponents'] : ['我方阵容', '敌方阵容']
    return {
      side,
      name: ownSide === undefined ? (english ? 'Team ' : '队伍 ') + (side + 1) : labels[index],
      members, kills, covered, complete: members.length > 0 && covered === members.length
    }
  })
  const breakdown = roles.map(role => ({
    role, label: roleLabels[role][english ? 1 : 0],
    counts: teams.map(team => team.members.filter(m => m.roles.includes(role)).length)
  }))
  return { teams, breakdown }
}
