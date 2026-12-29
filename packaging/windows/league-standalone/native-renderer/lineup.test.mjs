import assert from 'node:assert/strict'
import test from 'node:test'
import { championUsage, analyzeLineup, rankText, displayGroups, gameLabel, teamHistoryState } from '../lineup.ts'

test('mastery without history is retriable, while a verified empty page is complete', () => {
  const members = ['me', 'peer', 'empty', 'ready', 'new'].map(key => ({ id: 22, key }))
  members.push({ id: null, key: 'unknown' })
  const profiles = {
    me: { recentAram: null, mastery: [{ championId: 22 }] },
    peer: { recentAram: null, ranked: {} },
    empty: { recentAram: [] },
    ready: { recentAram: Array(50).fill({}) }
  }
  const failures = { me: true, peer: true }
  const state = teamHistoryState(members, profiles, failures)
  assert.deepEqual(state.pending.map(m => m.key), ['me', 'peer', 'new'])
  assert.equal(state.retry, false)
  const retry = teamHistoryState(members.slice(0, 4), profiles, failures)
  assert.deepEqual(retry.pending.map(m => m.key), ['me', 'peer'])
  assert.equal(retry.retry, true)
  assert.equal(retry.scrollable, false)
  assert.equal(teamHistoryState([members[2]], profiles, {}).scrollable, false)
  assert.equal(teamHistoryState([members[3]], profiles, {}).scrollable, true)
  assert.equal(teamHistoryState([members[3]], profiles, { ready: true }).retry, true)
})

const catalog = {
  22: { name: '艾希', roles: ['marksman', 'Support'] },
  103: { name: '阿狸', roles: ['Mage', 'ASSASSIN', 'mage'] },
  55: { name: '卡特琳娜', roles: ['assassin'] }
}

test('the local team comes first and a secondary role counts only once per champion', () => {
  const { teams, breakdown } = analyzeLineup({ teams: [[55], [22, 103]], local: [1, 1] }, catalog, false)
  assert.deepEqual(teams.map(t => t.name), ['我方阵容', '敌方阵容'])
  assert.deepEqual(teams[0].members.map(m => [m.name, m.self]), [['艾希',false],['阿狸',true]])
  assert.deepEqual(breakdown.find(r => r.role === 'mage').counts, [1,0])
  assert.deepEqual(breakdown.find(r => r.role === 'assassin').counts, [1,1])
  assert.deepEqual(breakdown.find(r => r.role === 'tank').counts, [0,0])
  assert.ok(teams.every(t => t.complete))
})

test('unattributed, missing and repeated slots remain distinct when the catalog loads late', () => {
  const source = { teams: [[22, null, 22, 77], []], local: null }
  const pending = analyzeLineup(source, {}, true)
  assert.deepEqual(pending.teams.map(t => t.name), ['Team 1', 'Team 2'])
  assert.equal(pending.teams[0].members[1].name, 'Pending')
  assert.ok(!pending.teams.some(t => t.complete || t.members.some(m => m.self)))
  const { teams, breakdown } = analyzeLineup(source, catalog, true)
  assert.deepEqual(teams.map(t => t.covered), [2,0])
  assert.equal(teams[0].members[3].name, '#77')
  assert.deepEqual(breakdown.find(r => r.role === 'support').counts, [2,0])
  assert.ok(!teams[0].complete)
})

test('team ordering preserves spell and score slots, with no totals for partial data', () => {
  const source = {
    teams: [[55, null], [22, 103]], local: [1, 1],
    spells: [[null, null], [[4, 6], [4, 32]]]
  }
  const row = kills => ({ kills, deaths: 1, assists: 3, level: 10, items: [], cs: 8 })
  const { teams } = analyzeLineup(source, catalog, false, [[row(0), null], [row(0), row(7)]])
  assert.deepEqual(teams.map(team => team.kills), [null, null])
  const own = teams[0].members[1]
  assert.equal(own.self, true)
  assert.deepEqual(own.spells, [4, 32])
  assert.equal(own.score.kills, 7)
  assert.equal(teams[0].members[0].score.kills, 0)
  assert.deepEqual(teams[1].members[1].spells, [])
  assert.equal(teams[1].members[1].score, null)
  assert.equal(analyzeLineup(source, catalog, false).teams[0].kills, null)
  const full = analyzeLineup({ teams: [[22, 55, 103, 77, 81], []], local: null }, catalog, true,
    [[row(0), row(7), row(1), row(4), row(3)], []])
  assert.equal(full.teams[0].kills, 15)
})

test('rank display distinguishes no data and a valid zero LP', () => {
  const rank = { tier: 'GOLD', division: 'IV', lp: 0 }
  assert.equal(rankText(rank, false), '黄金 IV 0 胜点')
  assert.equal(rankText(rank, true), 'GOLD IV 0 LP')
  assert.equal(rankText(null, false), '暂无段位')
})

test('use original side and slot after sorting, even for repeated picks', () => {
  const { teams } = analyzeLineup({teams: [[22], [22, 22]], local: [1, 1]}, catalog, false)
  const slots = teams.flatMap(team => team.members.map(m => [m.key, m.side, m.slot, m.self]))
  assert.deepEqual(slots, [['1/0',1,0,false], ['1/1',1,1,true], ['0/0',0,0,false]])
})

test('confirmed and inferred party labels follow original side and slot after team reversal', () => {
  const lineup = { teams: [[22,55],[103,22]], local:[1,0], parties:[['1/0','1/1']] }
  const initial = displayGroups(undefined, lineup)
  assert.equal(initial[0].source, 'client')
  assert.equal(initial[0].winRateTeamInfo, null)
  const groups = displayGroups({ groups: [
    {players:['1/0','1/1'],source:'client',kind:'loss-rate-team',together:4},
    {players:['0/0','0/1'],source:'history',kind:null,together:6}
  ] }, lineup)
  assert.equal(groups[0].premadeId, 'A')
  assert.equal(groups[0].winRateTeamInfo.type, 'loss-rate-team')
  assert.deepEqual(groups[1].puuids, ['0/0','0/1'])
  assert.equal(groups[1].premadeId, 'B')
  assert.equal(groups[1].source, 'history')
  assert.equal(analyzeLineup(lineup, catalog, false).teams[0].side, 1)
  assert.deepEqual(displayGroups(undefined, {teams:[[],[]],local:null}), [])
  assert.equal(gameLabel('KIWI', false), '海克斯大乱斗')
  assert.equal(gameLabel('ARAM', true), 'ARAM')
})

test('usage preserves recent order or switches to mastery without inferring recent results', () => {
  const rows = Array.from({ length: 12 }, (_, i) => ({ championId: i + 1, championLevel: 12 - i, championPoints: 4000 - i }))
  const recent = [{ id: 4, count: 2 }, { id: 99, count: 1 }]
  const normal = championUsage(recent, rows, false)
  assert.deepEqual(normal.map(c => c.id), [4, 99])
  assert.equal(normal[0].mastery, rows[3])
  assert.equal(normal[1].mastery, undefined)
  const byPoints = championUsage(recent, rows, true)
  assert.equal(byPoints.length, 9)
  assert.equal(byPoints[3].recent, recent[0])
  assert.equal(byPoints[0].recent, undefined)
  assert.deepEqual(championUsage([], rows, false).map(c => c.id), [1,2,3,4,5,6,7,8,9])
  for (const empty of [null, [], undefined]) {
    assert.deepEqual(championUsage(recent, empty, true).map(c => c.id), [4, 99])
    assert.deepEqual(championUsage([], empty, true), [])
  }
})
