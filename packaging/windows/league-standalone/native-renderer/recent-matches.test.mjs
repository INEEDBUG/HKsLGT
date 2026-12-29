import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { stripTypeScriptTypes } from 'node:module'
import test from 'node:test'

const source = readFileSync(new URL('../LeagueRecentMatches.vue', import.meta.url), 'utf8')
const script = stripTypeScriptTypes(source.slice(source.indexOf('const props'), source.indexOf('</script>')))

function mount() {
  const requests = []
  const client = { auth: { pid: 7 }, isConnected: true, summoner: { me: { puuid: 'SELF' } }, gameflow: { phase: 'Lobby' } }
  const getMatchHistory = (player, start, end, { signal }) => {
    const { promise, resolve, reject } = Promise.withResolvers()
    requests.push({ player, start, end, signal, reject, reply: games => resolve({ data: { games: { games } } }) })
    return promise
  }
  const ref = value => ({ value })
  let notify
  const bindings = {
    ref, shallowRef: ref, computed: get => ({ get value() { return get() } }),
    defineProps: () => ({ english: false }), defineEmits: () => {},
    useLeagueClientStore: () => client, useSgpStore: () => ({ availability: { sgpServerId: 'DEMO' } }),
    LeagueClientRenderer: {}, useInstance: () => ({ api: { matchHistory: { getMatchHistory } } }),
    computeWinResult: () => ({ result: 'win' }),
    onActivated() {}, onDeactivated() {}, onScopeDispose() {},
    watch(sources, callback) {
      let previous = []
      notify = () => {
        const next = sources.map(source => typeof source === 'function' ? source() : source.value)
        callback(next, previous)
        previous = next
      }
      notify()
    }
  }
  const setup = new Function(...Object.keys(bindings), script + '\nreturn { status, statusText, matches, selectedId, selected, retry, filter, changeMode, modeOptions, buildGroups, turnPage }')
  return { ...setup(...Object.values(bindings)), notify, client, requests }
}

function game(id, puuid = 'SELF') {
  return {
    gameId: id, gameDuration: 120, gameCreation: id * 1000, gameMode: 'KIWI',
    participantIdentities: [{ participantId: 1, player: { puuid } }],
    participants: [{ championId: 22, participantId: 1, stats: {
      win: true, kills: id, deaths: 0, assists: 7, totalDamageDealtToChampions: id * 10,
      totalDamageTaken: null, champLevel: 11, goldEarned: -4, totalMinionsKilled: 0
    } }]
  }
}

const flush = () => new Promise(setImmediate)

test('mode counts and the four visible rows use the same verified page, filtering before limiting', async () => {
  const view = mount()
  const normal = id => ({ ...game(id), gameMode: 'ARAM' })
  const ambiguous = game(12)
  ambiguous.participants.push(ambiguous.participants[0])
  view.requests[0].reply([
    normal(6), normal(5), normal(4), normal(3), game(2), game(1), game(1),
    { ...game(11), gameMode: 'CHERRY' }, game(10, 'someone-else'), ambiguous
  ])
  await flush()
  assert.deepEqual(view.matches.value.map(row => row.gameId), [6, 5, 4, 3])
  assert.deepEqual(view.modeOptions.value.map(o => [o.key, o.count]), [['all', 6], ['KIWI', 2], ['ARAM', 4]])
  view.turnPage(1)
  assert.deepEqual(view.matches.value.map(row => row.gameId), [2, 1])
  view.turnPage(-1)
  assert.deepEqual(view.matches.value.map(row => row.gameId), [6, 5, 4, 3])
  view.turnPage(1)
  view.changeMode('KIWI')
  assert.deepEqual(view.matches.value.map(row => row.gameId), [2, 1])
  view.selectedId.value = 2
  view.changeMode('ARAM')
  assert.equal(view.selectedId.value, null)
  assert.equal(view.requests.length, 1)
  view.client.gameflow.phase = 'EndOfGame'
  view.notify()
  view.requests[1].reply([game(15)])
  await flush()
  assert.equal(view.matches.value.length, 0)
  assert.match(view.statusText.value, /极地大乱斗/)
  view.changeMode('KIWI')
  assert.equal(view.matches.value[0].gameId, 15)
  view.client.summoner.me.puuid = 'new'
  view.notify()
  assert.equal(view.filter.value, 'all')
  assert.ok(view.modeOptions.value.every(o => o.count === 0))
})

test('the 20-game window never fetches older games and clamps a last page after a refresh', async () => {
  const view = mount()
  view.requests[0].reply(Array.from({ length: 21 }, (_, i) => game(21 - i)))
  await flush()
  assert.equal(view.modeOptions.value[0].count, 20)
  for (let i = 0; i < 5; i++) view.turnPage(1)
  assert.deepEqual(view.matches.value.map(row => row.gameId), [5, 4, 3, 2])
  assert.equal(view.requests.length, 1)
  view.client.gameflow.phase = 'EndOfGame'
  view.notify()
  view.requests[1].reply([game(3)])
  await flush()
  assert.deepEqual(view.matches.value.map(row => row.gameId), [3])
  view.turnPage(-1)
  assert.deepEqual(view.matches.value.map(row => row.gameId), [3])
})

test('equipped items and Mayhem augments use only self slots, current catalog names and safe ID fallbacks', async () => {
  const view = mount()
  const own = game(1)
  Object.assign(own.participants[0].stats, {
    playerAugment1: 1133, playerAugment2: 0, playerAugment3: 42, playerAugment4: -1,
    playerAugment5: 2.5, playerAugment6: 2200, item0: 1001, item1: 1001, item2: '3001',
    item3: 0, item4: null, item5: Number.MAX_SAFE_INTEGER + 1, item6: 3340
  })
  own.participants.unshift({ participantId: 2, stats: { playerAugment1: 2000, item0: 8001 } })
  view.client.gameData = { augments: {}, items: {} }
  view.requests[0].reply([own, { ...own, gameId: 2, gameCreation: 2000, gameMode: 'ARAM' }, game(3)])
  await flush()
  const [empty, normal, mayhem] = view.matches.value
  assert.deepEqual(empty.augmentIds, [])
  assert.deepEqual(empty.itemIds, [])
  assert.deepEqual(normal.augmentIds, [])
  assert.deepEqual(mayhem.augmentIds, [1133, 42, 2200])
  assert.deepEqual(mayhem.itemIds, [1001, 1001, 3340])
  view.selectedId.value = mayhem.gameId
  const labels = group => group.entries.map(entry => entry.name)
  assert.deepEqual(labels(view.buildGroups.value[0]), ['#1133', '#42', '#2200'])
  const aug = '/lol-game-data/assets/ASSETS/Maps/Particles/Kiwi/MagicMissile_small.png'
  const boot = '/lol-game-data/assets/ASSETS/Items/Icons2D/1001.png'
  view.client.gameData.augments = {
    1133: { id: 1133, nameTRA: '魔法飞弹', augmentSmallIconPath: aug },
    42: { id: 42, nameTRA: 'Arena only', augmentSmallIconPath: aug },
    2200: { id: 1133, nameTRA: 'Wrong ID', augmentSmallIconPath: aug }
  }
  view.client.gameData.items = { 1001: { id: 1001, name: '鞋子', iconPath: boot } }
  const [augments, items] = view.buildGroups.value
  assert.deepEqual(labels(augments), ['魔法飞弹', '#42', '#2200'])
  assert.deepEqual(labels(items), ['鞋子', '鞋子', '#3340'])
  assert.deepEqual(augments.entries.map(e => e.icon), [aug, undefined, undefined])
  assert.deepEqual(items.entries.map(e => e.icon), [boot, boot, undefined])
  view.client.gameData.items[1001].iconPath = 'https://example.invalid/untrusted'
  assert.equal(view.buildGroups.value[1].entries[0].icon, undefined)
  view.selectedId.value = normal.gameId
  assert.deepEqual(view.buildGroups.value.map(g => g.kind), ['items'])
  view.selectedId.value = empty.gameId
  assert.ok(view.buildGroups.value.every(group => group.entries.length === 0))
  assert.match(source, /v-else.*客户端未提供/)
  assert.equal(view.requests.length, 1)
})

test('each row selects its own details with no extra calls and refresh tracks game ID, never row position', async () => {
  const view = mount()
  const first = view.requests[0]
  assert.deepEqual([first.player, first.start, first.end], ['self', 0, 19])
  first.reply([game(1), game(3), game(2), game(2), game(4), game(5)])
  await flush()
  assert.deepEqual(view.matches.value.map(row => row.gameId), [5, 4, 3, 2])
  view.selectedId.value = 5
  assert.equal(view.selected.value.totalDamageDealtToChampions, 50)
  view.selectedId.value = 3
  const match = view.selected.value
  assert.deepEqual([match.kills, match.totalDamageDealtToChampions, match.totalDamageTaken,
    match.totalMinionsKilled, match.goldEarned], [3, 30, null, 0, null])
  assert.equal(view.requests.length, 1)
  view.client.gameflow.phase = 'EndOfGame'
  view.notify()
  assert.equal(view.selected.value.gameId, 3)
  view.requests[1].reply([game(6), game(3)])
  await flush()
  assert.equal(view.selected.value.gameId, 3)
  view.client.gameflow.phase = 'Lobby'
  view.notify()
  view.client.gameflow.phase = 'EndOfGame'
  view.notify()
  view.requests[2].reply([game(8)])
  await flush()
  assert.equal(view.selectedId.value, null)
  assert.match(source, /@click="selectedId = match.gameId"/)
})

test('failed reads can retry in place, distinguish empty pages, and preserve same-session data on error', async () => {
  const view = mount()
  view.requests[0].reject(new Error('offline'))
  await flush()
  assert.equal(view.status.value, 'unavailable')
  view.retry()
  view.retry()
  assert.equal(view.requests.length, 2)
  view.requests[1].reply([game(1)])
  await flush()
  view.selectedId.value = 1
  view.client.gameflow.phase = 'EndOfGame'
  view.notify()
  view.requests[2].reply([game(2, 'someone-else')])
  await flush()
  assert.equal(view.status.value, 'unavailable')
  assert.equal(view.selected.value.gameId, 1)
  view.retry()
  view.requests[3].reply([{ ...game(1), gameMode: 'CLASSIC' }])
  await flush()
  assert.equal(view.status.value, 'ready')
  assert.equal(view.selectedId.value, null)
  assert.deepEqual(view.matches.value, [])
})

test('switching player or disconnecting drops the open result and ignores stale reads', async () => {
  const view = mount()
  view.requests[0].reply([game(1)])
  await flush()
  view.selectedId.value = 1
  view.client.gameflow.phase = 'EndOfGame'
  view.notify()
  view.client.summoner.me.puuid = 'NEW'
  view.notify()
  assert.equal(view.selectedId.value, null)
  assert.deepEqual(view.matches.value, [])
  assert.equal(view.requests[1].signal.aborted, true)
  view.requests[2].reply([game(22, 'NEW')])
  view.requests[1].reply([game(11)])
  await flush()
  assert.deepEqual(view.matches.value.map(row => row.gameId), [22])
  view.selectedId.value = 22
  view.client.isConnected = false
  view.notify()
  assert.equal(view.selectedId.value, null)
  assert.deepEqual(view.matches.value, [])
  assert.equal(view.status.value, 'idle')
})
