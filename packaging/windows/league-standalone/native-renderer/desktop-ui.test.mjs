import assert from 'node:assert/strict'
import { join, resolve } from 'node:path'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { stripTypeScriptTypes } from 'node:module'
import { createNativeRendererConfig } from './build.mjs'

const source = resolve('staged-league-fixture')
const plugin = createNativeRendererConfig({}, source, resolve('out')).plugins[0]
function render(filename, input) {
  return plugin.transform(input, join(source, 'src/renderer/src-main-window', filename))?.code ?? input
}

test('main navigation exposes current, disabled and keyboard states for collapsed and expanded menus', () => {
  const menu = render('components/sidebar/SidebarMenu.vue', '<div class="menu-item" :data-key="item.key" @click="item.isDisabled ? undefined : handleMenuChange(item.key)">')
  assert.match(menu, /:aria-current=.*currentActiveItem/)
  assert.match(menu, /:aria-disabled="item.isDisabled"/)
  assert.match(menu, /:tabindex="item.isDisabled \? -1 : 0"/)
  assert.match(menu, /:aria-label="item.name"/)
  for (const key of ['enter','space']) {
    assert.ok(menu.includes(`@keydown.${key}.prevent="!$event.repeat && !item.isDisabled && handleMenuChange(item.key)"`))
  }
})

test('main window loads grouped surfaces and a persistent keyboard focus mark, preserving native drag reset', () => {
  const main = render('App.vue', '<style scoped>')
  assert.match(main, /--hk-surface:/)
  assert.match(main, /:focus-visible/)
  assert.match(main, /prefers-reduced-motion/)
  assert.match(main, /-webkit-app-region: initial !important/)
})

test('the overview announces ready check, reconnect and post-game states instead of reporting idle', () => {
  const view = readFileSync(new URL('../LeagueOverview.vue', import.meta.url), 'utf8')
  const phase = view.match(/const phase = computed\(\(\) => \{([\s\S]*?)\n\}\)/)[1]
  const label = new Function('client', 'english', phase)
  for (const state of ['ReadyCheck','Reconnect','PreEndOfGame','WaitingForStats','EndOfGame']) {
    for (const en of [true, false]) {
      const value = label({isConnected:true,gameflow:{phase:state}}, {value:en})
      assert.ok(value && value !== 'Ready to use' && value !== '工具箱可用', state)
    }
  }
})


test('overview projects only the current summoner’s unambiguous ARAM results', () => {
  const source = readFileSync(new URL('../LeagueRecentMatches.vue', import.meta.url), 'utf8')
  const body = source.slice(source.indexOf('function projectMatch('), source.indexOf('const outcomeText'))
  const project = new Function('computeWinResult', stripTypeScriptTypes(body) + '\nreturn projectMatch')(() => 'win')
  const game = {
    gameMode: 'KIWI', gameId: 99, gameDuration: 1001, gameCreation: 2000000,
    participantIdentities: [
      { participantId: 2, player: { puuid: 'SELF' } },
      { participantId: 1, player: { puuid: 'ally' } }
    ],
    participants: [
      { participantId: 1, championId: 44, stats: { kills: 1, deaths: 2, assists: 3, win: true } },
      { participantId: 2, championId: 22, stats: { kills: 7, deaths: 0, assists: 12, win: true } }
    ]
  }
  for (const gameMode of ['KIWI', 'ARAM']) {
    const row = project({ ...game, gameMode }, 'self')
    assert.deepEqual([row.championId, row.kills, row.deaths, row.assists], [22, 7, 0, 12])
  }
  assert.equal(project(game, 'other'), null)
  assert.equal(project({ ...game, gameMode: 'CLASSIC' }, 'self'), null)
  assert.equal(project({ ...game, participants: [...game.participants, game.participants[1]] }, 'self'), null)
  assert.equal(project({ ...game, participantIdentities: [...game.participantIdentities, game.participantIdentities[0]] }, 'self'), null)
})
