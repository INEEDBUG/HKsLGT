import assert from 'node:assert/strict'
import { join, resolve } from 'node:path'
import { readFileSync } from 'node:fs'
import test from 'node:test'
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
