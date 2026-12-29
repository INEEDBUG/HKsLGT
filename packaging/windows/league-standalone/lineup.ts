export type NativeLineup = {
  teams: [Array<number | null>, Array<number | null>]
  local: [number, number] | null
}
export const roleLabels = {
  tank: ['坦克', 'Tank'], fighter: ['战士', 'Fighter'], assassin: ['刺客', 'Assassin'],
  mage: ['法师', 'Mage'], marksman: ['射手', 'Marksman'], support: ['辅助', 'Support']
}
export type Role = keyof typeof roleLabels
const roles = Object.keys(roleLabels) as Role[]
type Catalog = Record<number, { name?: string | null; roles?: string[] | null }>

export function analyzeLineup(lineup: NativeLineup, catalog: Catalog, english: boolean) {
  const ownSide = lineup.local?.[0]
  const sides = ownSide === 1 ? [1, 0] : [0, 1]
  const teams = sides.map((side, index) => {
    const members = lineup.teams[side].map((id, slot) => {
      const entry = id ? catalog[id] : undefined
      const tags = entry?.roles?.map(role => role.toLowerCase()) ?? []
      return {
        id, self: ownSide === side && lineup.local?.[1] === slot,
        name: id ? entry?.name?.trim() || '#' + id : english ? 'Pending' : '等待确认',
        roles: roles.filter(role => tags.includes(role))
      }
    })
    const covered = members.filter(m => m.roles.length > 0).length
    const labels = english ? ['Your team', 'Opponents'] : ['我方阵容', '敌方阵容']
    return {
      name: ownSide === undefined ? (english ? 'Team ' : '队伍 ') + (side + 1) : labels[index],
      members, covered, complete: members.length > 0 && covered === members.length
    }
  })
  const breakdown = roles.map(role => ({
    role, label: roleLabels[role][english ? 1 : 0],
    counts: teams.map(team => team.members.filter(m => m.roles.includes(role)).length)
  }))
  return { teams, breakdown }
}
