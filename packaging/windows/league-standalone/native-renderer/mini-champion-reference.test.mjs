import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { stripTypeScriptTypes } from 'node:module'
import { resolve } from 'node:path'
import test from 'node:test'

import { createNativeRendererConfig } from './build.mjs'
import { MINI_CHAMPION_REFERENCE_MODULE } from './mini-renderer.mjs'

const source = readFileSync(new URL('./MiniChampionReference.vue', import.meta.url), 'utf8')
const script = stripTypeScriptTypes(source.slice(source.indexOf('type ChampionData'), source.indexOf('</script>')))

function draft(fields = {}) {
  return {
    phase: 'ChampSelect', championId: 22, bench: [55, 103], subsetChampionIds: [103, 1],
    pickableChampionIds: [103, 1], benchEnabled: true, timerPhase: 'BAN_PICK', ...fields
  }
}

function mount({ stored = new Map(), view = draft(), chinese = true } = {}) {
  const props = {
    view, chinese,
    canChoose: id => props.view?.pickableChampionIds?.includes(id) === true,
    champions: {
      1: { name: '安妮', alias: 'Annie', roles: ['Mage'] },
      22: { name: '艾希', alias: 'Ashe', roles: ['marksman', 'Support'] },
      103: { name: '阿狸', alias: 'Ahri', roles: ['Mage', 'Assassin'] }
    }
  }
  const document = { activeElement: null }
  const focus = []
  const calls = []
  const failures = { read: false, write: false }
  const watches = []
  const hooks = {}
  const bindings = {
    defineProps: () => props,
    ref: value => ({ value }),
    computed: get => ({ get value() { return get() } }),
    useId: () => 'reference-title',
    watch(getter, notify) {
      const read = typeof getter === 'function' ? getter : () => getter.value
      let previous = read()
      watches.push(() => {
        const next = read()
        if (!Object.is(next, previous)) notify(next)
        previous = next
      })
    },
    onDeactivated: callback => { hooks.deactivate = callback },
    onBeforeUnmount: callback => { hooks.unmount = callback },
    document,
    localStorage: {
      getItem(key) {
        if (failures.read) throw new Error('Synthetic read error')
        return stored.get(key) ?? null
      },
      setItem(key, value) {
        if (failures.write) throw new Error('Synthetic write error')
        calls.push([key, JSON.parse(value)])
        stored.set(key, value)
      }
    }
  }
  const setup = new Function(...Object.keys(bindings), script +
    '\nreturn { dialog, trigger, search, rows, visibleRows, labels, query, onlyFavorites, favorites, storageKey, storageIssue,' +
    ' open, close, toggleFavorite, handleKeydown }')
  const ui = setup(...Object.values(bindings))
  ui.dialog.value = {
    open: false,
    showModal() { this.open = true },
    close() { this.open = false }
  }
  for (const name of ['trigger', 'search']) {
    ui[name].value = {
      isConnected: true,
      getAttribute: () => null,
      focus() {
        document.activeElement = this
        focus.push(name)
      }
    }
  }
  return { ...ui, props, document, focus, calls, failures, ...hooks, flush: () => watches.forEach(notify => notify()) }
}

test('the virtual Mini component loads without replacing the stock selection component', () => {
  const plugin = createNativeRendererConfig({}, resolve('fixture'), resolve('out')).plugins[0]
  const file = plugin.resolveId(MINI_CHAMPION_REFERENCE_MODULE).replaceAll('\\', '/')
  assert.match(file, /\/src\/renderer\/src-aux-window\/components\/MiniChampionReference\.vue$/)
  assert.equal(plugin.load(file), source)
  assert.doesNotMatch(source, /\b(fetch|AkariIpcRenderer|useNativeAuxActivity|handleBenchSwapOrPick)\b/)
  assert.doesNotMatch(source, /<form\b|@keydown\.(enter|space)/)
  assert.match(source, /@keydown\.stop="handleKeydown"/)
  assert.match(source, /@keyup\.stop/)
})

test('shows the current, initial and bench sources in order with localized roles and existing availability', () => {
  const ui = mount()
  assert.deepEqual(ui.rows.value.map(({ id, origins, availability }) => [id, origins, availability]), [
    [22, ['self'], 'current'],
    [1, ['candidate'], 'available'],
    [55, ['bench'], 'unavailable'],
    [103, ['candidate', 'bench'], 'available']
  ])
  assert.deepEqual(ui.rows.value[0].roles, ['射手', '辅助'])
  assert.equal(ui.rows.value[2].name, '英雄 #55')
  ui.props.chinese = false
  assert.deepEqual(ui.rows.value[3].roles, ['Mage', 'Assassin'])
  assert.equal(ui.labels.value.bench, 'Bench')
  assert.equal(ui.rows.value[2].name, 'Champion #55')

  ui.props.view = draft({
    championId: null, subsetChampionIds: undefined, pickableChampionIds: null, bench: [0, 55, 55, 100_000]
  })
  assert.deepEqual(ui.rows.value.map(({ id, availability }) => [id, availability]), [[55, 'unknown']])
  ui.props.view = draft({ timerPhase: 'FINALIZATION' })
  assert.deepEqual(ui.rows.value.map(row => row.id), [22, 55, 103])
})

test('search and local favorites filter the reference while leaving the real bench order intact', () => {
  const ui = mount()
  ui.open()
  ui.query.value = '阿狸'
  assert.deepEqual(ui.visibleRows.value.map(row => row.id), [103])
  ui.query.value = '  ＡＮＮＩＥ  '
  assert.deepEqual(ui.visibleRows.value.map(row => row.id), [1])
  ui.query.value = '辅助'
  assert.deepEqual(ui.visibleRows.value.map(row => row.id), [22])
  ui.query.value = 'No champion'
  assert.deepEqual(ui.visibleRows.value, [])
  assert.deepEqual(ui.props.view.bench, [55, 103])
  assert.deepEqual(ui.calls, [])
  ui.query.value = ''
  ui.onlyFavorites.value = true
  assert.deepEqual(ui.visibleRows.value, [])
  ui.onlyFavorites.value = false
  ui.toggleFavorite(55)
  ui.toggleFavorite(103)
  ui.onlyFavorites.value = true
  assert.deepEqual(ui.visibleRows.value.map(row => row.id), [55, 103])
  ui.toggleFavorite(103)
  assert.deepEqual(ui.visibleRows.value.map(row => row.id), [55])
  ui.close()
  ui.open()
  assert.equal(ui.onlyFavorites.value, false)
  assert.deepEqual(ui.visibleRows.value.map(row => row.id), [22, 1, 55, 103])
})

test('favorite writes are local to the new key, validated, bounded and committed only after storage succeeds', () => {
  const otherKey = 'existing-automation-setting'
  const stored = new Map([[otherKey, '[22]']])
  const ui = mount({ stored })
  stored.set(ui.storageKey, '[103,103,0,1.1,"22",100000,22]')
  ui.open()
  assert.deepEqual(ui.favorites.value, [103, 22])
  ui.toggleFavorite(7777)
  assert.deepEqual(ui.calls, [])

  ui.failures.write = true
  ui.toggleFavorite(1)
  assert.equal(ui.storageIssue.value, 'saveFailed')
  assert.deepEqual(ui.favorites.value, [103, 22])
  assert.deepEqual(ui.calls, [])
  ui.failures.write = false
  ui.toggleFavorite(1)
  assert.deepEqual(ui.calls, [[ui.storageKey, [103, 22, 1]]])
  assert.equal(stored.get(otherKey), '[22]')
  assert.equal(ui.storageIssue.value, null)
  ui.close()
  ui.open()
  assert.deepEqual(ui.favorites.value, [103, 22, 1])
  ui.toggleFavorite(103)
  assert.deepEqual(ui.favorites.value, [22, 1])

  ui.close()
  stored.set(ui.storageKey, JSON.stringify(Array.from({ length: 257 }, (_, index) => index + 200)))
  ui.open()
  assert.equal(ui.favorites.value.length, 256)
  ui.toggleFavorite(1)
  assert.equal(ui.storageIssue.value, 'limitReached')
  assert.equal(ui.calls.length, 2)

  ui.close()
  ui.failures.read = true
  ui.open()
  assert.equal(ui.storageIssue.value, 'loadFailed')
  ui.toggleFavorite(1)
  assert.equal(ui.calls.length, 2)
})

test('the modal owns focus, ignores Enter, Space and IME confirmation, and Escape restores the opener', () => {
  const ui = mount()
  ui.open()
  assert.equal(ui.dialog.value.open, true)
  assert.deepEqual(ui.focus, ['search'])
  let prevented = 0
  const event = (key, properties = {}) => ({ key, ...properties, preventDefault() { prevented++ } })
  ui.handleKeydown(event('Enter'))
  ui.handleKeydown(event(' '))
  ui.handleKeydown(event('Enter', { isComposing: true, keyCode: 229 }))
  ui.handleKeydown(event('Escape', { isComposing: true }))
  assert.equal(prevented, 0)
  assert.equal(ui.dialog.value.open, true)
  assert.deepEqual(ui.calls, [])

  ui.handleKeydown(event('Escape'))
  assert.equal(prevented, 1)
  assert.equal(ui.dialog.value.open, false)
  assert.deepEqual(ui.focus, ['search', 'trigger'])
})

test('the panel uses the latest draft and abandons lost controls on changes, disconnect and deactivation', () => {
  const ui = mount()
  ui.open()
  ui.document.activeElement = { getAttribute: () => '103' }
  ui.props.view = draft({ bench: [], subsetChampionIds: [], pickableChampionIds: [] })
  ui.flush()
  assert.deepEqual(ui.rows.value.map(row => row.id), [22])
  assert.deepEqual(ui.focus, ['search', 'search'])
  ui.toggleFavorite(103)
  assert.deepEqual(ui.calls, [])

  ui.props.view = null
  ui.flush()
  assert.equal(ui.dialog.value.open, false)
  assert.equal(ui.rows.value.length, 0)
  ui.open()
  assert.equal(ui.dialog.value.open, false)
  ui.props.view = draft({ championId: null, bench: [], subsetChampionIds: [] })
  ui.flush()
  ui.open()
  assert.equal(ui.dialog.value.open, true)
  assert.equal(ui.rows.value.length, 0)
  ui.deactivate()
  assert.equal(ui.dialog.value.open, false)
  assert.ok(!ui.focus.includes('trigger'))
})
