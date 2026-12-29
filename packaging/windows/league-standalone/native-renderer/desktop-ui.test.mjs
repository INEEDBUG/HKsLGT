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

test('sidebar and About use the same glass mark and match the overview tile corner ratio', () => {
  const stage = readFileSync(new URL('../stage.ps1', import.meta.url), 'utf8')
  const css = readFileSync(new URL('./desktop-ui.css', import.meta.url), 'utf8')
  const svg = readFileSync(new URL('./artwork/toolbox.svg', import.meta.url), 'utf8')
  const view = readFileSync(new URL('../LeagueOverview.vue', import.meta.url), 'utf8')
  const tile = view.match(/\.tile \{[^}]*width: (\d+)px;[^}]*border-radius: (\d+)px;/)
  const plate = svg.match(/<rect[^>]*width="(\d+)"[^>]*rx="(\d+)"/)
  assert.equal(Number(plate[2]) / Number(plate[1]), Number(tile[2]) / Number(tile[1]))
  assert.match(stage, /import toolboxLogo from '@renderer-shared\/assets\/logo\/hkslgt-toolbox\.svg'/)
  assert.match(stage, /<img :src="toolboxLogo" class="league-sidebar-mark"/)
  assert.match(stage, /\$oldStartupMark '<img :src="toolboxLogo"/)
  assert.match(stage, /alt="HKsLGT"/)
  assert.equal(stage.match(/<LeagueAkariSpan bold text="HKsLGT"/g)?.length, 2)
  assert.doesNotMatch(css.match(/\.app-sidebar__logo-icon \{[^}]+/)[0], /background: #|border-radius:/)
})

test('Windows artwork contains a distinct PNG at every supported icon size', () => {
  const ico = readFileSync(new URL('./artwork/toolbox.ico', import.meta.url))
  const sizes = [16, 24, 32, 48, 64, 256]
  assert.equal(ico.readUInt32LE(0), 0x00010000)
  assert.equal(ico.readUInt16LE(4), sizes.length)
  for (const [index, size] of sizes.entries()) {
    const entry = 6 + index * 16
    const offset = ico.readUInt32LE(entry + 12)
    assert.equal(ico[entry] || 256, size)
    assert.equal(ico[entry + 1] || 256, size)
    assert.equal(ico.readUInt32BE(offset), 0x89504e47)
    assert.equal(ico.readUInt32BE(offset + 16), size)
    assert.equal(ico.readUInt32BE(offset + 20), size)
    assert.ok(offset + ico.readUInt32LE(entry + 8) <= ico.length)
  }
})

test('the main window keeps glass and wallpaper independent of the cached overview', () => {
  const css = render('App.vue', '<style scoped>')
  const stage = readFileSync(new URL('../stage.ps1', import.meta.url), 'utf8')
  assert.match(stage, /'App\.vue'[^@]+@'[\s\S]*?\nprovideLeagueAppearance\(\)/)
  assert.match(css, /\.app-frame::before\s*\{[^}]*var\(--hk-art\)/)
  assert.doesNotMatch(css, /\.app-frame:has\(\.league-overview\)::before/)
  const glass = css.match(/([^{}]+)\{[^{}]*background:[^{}]*var\(--hk-panel\);[^{}]*backdrop-filter: var\(--hk-blur\)/)
  assert.ok(glass)
  for (const target of ['.hk-page-tabs', '.settings-section-body', '.search-status', '.hk-history', '.hk-game', '.n-modal']) {
    assert.ok(glass[1].includes(target), target)
  }
  for (const selector of [':root.reduce-glass', '@media (prefers-reduced-transparency: reduce)']) {
    const fallback = css.slice(css.indexOf(selector)).split('}')[0]
    assert.ok(fallback.includes('--hk-blur: none'))
    assert.ok(fallback.includes('--hk-panel: var(--hk-surface)'))
  }
})

test('the overview announces ready check, reconnect and post-game states instead of reporting idle', () => {
  const phase = readFileSync(new URL('../game-phase.ts', import.meta.url), 'utf8')
  const label = new Function(stripTypeScriptTypes(phase.replace('export ', '')) + '\nreturn gamePhaseLabel')()
  assert.equal(label('InProgress', false), '对局进行中')
  assert.equal(label('InProgress', true), 'In a match')
  for (const state of ['ReadyCheck','Reconnect','PreEndOfGame','WaitingForStats','EndOfGame']) {
    for (const en of [true, false]) {
      const value = label(state, en)
      assert.ok(value && value !== label('', en), state)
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
