import assert from 'node:assert/strict'
import { join, resolve } from 'node:path'
import test from 'node:test'

import { createNativeRendererConfig } from './build.mjs'
import { MINI_ACTIVITY_MODULE, patchNativeMini } from './mini-renderer.mjs'

const sourceRoot = resolve('fixture')
const rendererRoot = join(sourceRoot, 'src/renderer')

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
  assert.match(native, /:aria-disabled="!canChooseCard\(c\.championId\)"/)
  assert.match(native, /@click="\(\) => handleBenchSwapOrPick\(c\.championId\)"/)
  assert.match(native, /@keydown\.enter\.prevent="handleBenchSwapOrPick\(c\.championId\)"/)
  assert.match(native, /@keydown\.space\.prevent="handleBenchSwapOrPick\(c\.championId\)"/)
  assert.match(native, /@contextmenu\.prevent="handleBenchSwapOrPick\(c\.championId, false\)"/)
})

test('Mini bench heading shows the current champion without a champion reference control', () => {
  const source = '<template>\n' +
    '  <NCard size="small" v-if="combinedChampions && gameMode">\n' +
    '    <div class="flex items-center justify-center">\n      <div class="flex flex-col items-center gap-1">\n' +
    '      <NDivider vertical />\n' +
    '    <div class="grid grid-cols-5 gap-1">\n' +
    '  </NCard>\n' +
    '</template>\n' +
    "<script setup lang='ts'>\n" +
    "import { useLeagueClientStore } from '@renderer-shared/shards/league-client/store'\n" +
    '</script>\n'
  const native = patchMini(source, 'components/BenchChampionsMini.vue')
  assert.doesNotMatch(native, /MiniChampionReference|mini-champion-reference|reference-(entry|dialog|search)|data-reference-favorite/)
  assert.match(native, /<\/h2>\s+<div class="mini-current">\s+<span[^>]+class="mini-current-name truncate">/)
  assert.match(native, /v-if="combinedChampions \|\| lcs\.champSelect\.currentChampion \|\| view\?\.subsetChampionIds\?\.length"/)
  assert.match(native, /v-if="combinedChampions" class="bench grid grid-cols-5 gap-1"/)
})

test('the renderer loads Mini activity without a virtual champion reference component', () => {
  const plugin = createNativeRendererConfig({}, sourceRoot, resolve('out')).plugins[0]
  const removedComponent = join(rendererRoot, 'src-aux-window/components/MiniChampionReference.vue').replaceAll('\\', '/')
  assert.equal(plugin.resolveId('virtual:mgs-league-mini-champion-reference'), undefined)
  assert.equal(plugin.load(removedComponent), undefined)
  assert.match(plugin.load(plugin.resolveId(MINI_ACTIVITY_MODULE)), /export function useNativeAuxActivity\(/)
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
