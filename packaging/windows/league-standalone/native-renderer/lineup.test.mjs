import assert from 'node:assert/strict'
import test from 'node:test'
import { analyzeLineup } from '../lineup.ts'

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
