import assert from 'node:assert/strict'
import { join, resolve } from 'node:path'
import test from 'node:test'

import { patchNativeMini } from './mini-renderer.mjs'

const rendererRoot = resolve('fixture/src/renderer')

function patchMini(source, file) {
  const filename = join(rendererRoot, 'src-aux-window', file).replaceAll('\\', '/')
  return patchNativeMini(source, filename, rendererRoot,
    (code, anchor, replacement) => code.replace(anchor, replacement))
}

test('Mini bench displays full artwork and retains its selection controls', () => {
  const source =
    '<ChampionIcon\n' +
    '              class="size-8 cursor-pointer rounded-sm border border-black/10 dark:border-white/10"\n' +
    '              :champion-id="c.championId"\n' +
    '              @click="() => handleBenchSwapOrPick(c.championId)"\n' +
    '              @click.right="handleBenchSwapOrPick(c.championId, false)" />'
  const native = patchMini(source, 'components/BenchChampionsMini.vue')
  assert.match(native, /:stretched="false"/)
  assert.doesNotMatch(native, /\brounded-sm\b/)
  assert.match(native, /role="button"/)
  assert.match(native, /@click="\(\) => handleBenchSwapOrPick\(c\.championId\)"/)
  assert.match(native, /@keydown\.enter\.prevent="handleBenchSwapOrPick\(c\.championId\)"/)
  assert.match(native, /@contextmenu\.prevent="handleBenchSwapOrPick\(c\.championId, false\)"/)
})

test('Mini uses the same square size for occupied and empty bench slots and contains both icon sources', () => {
  const app = patchMini('<style></style>', 'App.vue')
  const slots = app.match(/\.mini-bench-card \.bench :is\(\[role="button"\], \.mini-empty-slot\)\s*\{([^}]+)\}/)?.[1]
  assert.ok(slots)
  assert.match(slots, /width:\s*min\(100%, 43px\);/)
  assert.match(slots, /height:\s*auto;/)
  assert.match(slots, /aspect-ratio:\s*1;/)
  assert.match(slots, /box-sizing:\s*border-box/)
  assert.match(app, /\.mini-bench-card \.bench \.champion-icon,\s*\.mini-bench-card \.bench \.plain-img\s*\{\s*object-fit:\s*contain;/)
})
