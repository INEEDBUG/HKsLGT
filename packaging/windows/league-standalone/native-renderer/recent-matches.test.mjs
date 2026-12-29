import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { stripTypeScriptTypes } from 'node:module'
import test from 'node:test'

const source = readFileSync(new URL('../LeagueRecentMatches.vue', import.meta.url), 'utf8')
const script = stripTypeScriptTypes(source.slice(source.indexOf('const props'), source.indexOf('</script>')))

function mount() {
  const requests = []
  const games = [], timelines = []
  const request = list => (id, { signal }) => {
    const { promise, resolve, reject } = Promise.withResolvers()
    list.push({ id, signal, reject, reply: data => resolve({ data }) })
    return promise
  }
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
    nextTick: () => Promise.resolve(),
    useAppCommonStore: () => ({ settings: { streamerMode: false } }),
    PlayerTabsRenderer: {}, LeagueClientRenderer: {}, useInstance: () => ({
      useNavigateToTab: () => ({ navigateToTabByPuuid() {} }),
      api: { matchHistory: { getMatchHistory, getGame: request(games), getTimeline: request(timelines) } }
    }),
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
  const setup = new Function(...Object.keys(bindings), script + '\nreturn { status, statusText, matches, selectedId, openDetails, previewSummary, previewPuuid, loadTimeline, previewTimeline, loadingSummary, updateDetailsVisibility, retry, filter, changeMode, modeOptions, turnPage }')
  return { ...setup(...Object.values(bindings)), notify, client, requests, games, timelines }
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

test('both home portrait lists use the shared game image fallback and have a text fallback', () => {
  const overview = readFileSync(new URL('../LeagueOverview.vue', import.meta.url), 'utf8')
  for (const component of [source, overview]) {
    assert.match(component, /<LcuImage :src="championIconUri\(/)
    assert.doesNotMatch(component, /LeagueClientRenderer\.url\(championIconUri/)
    assert.match(component, /\.name\?\.slice\(0, 2\) \|\| \w+\.championId/)
  }
})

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

test('home opens the full card for the selected match only, keeping the complete roster and build', async () => {
  const view = mount()
  view.requests[0].reply([game(1), game(3), game(2), game(4), game(5)])
  await flush()
  assert.deepEqual(view.matches.value.map(row => row.gameId), [5, 4, 3, 2])
  await view.openDetails(1) // not visible
  assert.equal(view.games.length, 0)
  const a = view.openDetails(5)
  const b = view.openDetails(3)
  assert.deepEqual(view.games.map(r => r.id), [5, 3])
  assert.equal(view.games[0].signal.aborted, true)
  const full = game(3, 'SeLf')
  Object.assign(full.participants[0].stats, { item0: 3031, playerAugment1: 3078 })
  full.participants.push({ participantId: 2, championId: 103 })
  full.participantIdentities.push({ participantId: 2, player: { puuid: 'PEER' } })
  view.games[1].reply(full)
  await b
  view.games[0].reply(game(5))
  await a
  assert.equal(view.previewPuuid.value, 'SeLf')
  assert.deepEqual(view.previewSummary.value, { source: 'lcu', gameId: 3, data: full })
  assert.equal(view.timelines.length, 0)
  const loading = view.loadTimeline(view.previewSummary.value)
  await view.loadTimeline(view.previewSummary.value)
  assert.deepEqual(view.timelines.map(r => r.id), [3])
  view.timelines[0].reject(new Error('offline'))
  await loading
  assert.equal(view.previewTimeline.value, null)
  const retry = view.loadTimeline(view.previewSummary.value)
  view.timelines[1].reply({ frames: [] })
  await retry
  assert.equal(view.previewTimeline.value.gameId, 3)
  assert.equal(view.requests.length, 1)
  view.client.gameflow.phase = 'EndOfGame'
  view.notify()
  view.requests[1].reply([game(6), game(3)])
  await flush()
  assert.equal(view.previewSummary.value.gameId, 3)
  view.updateDetailsVisibility(false)
  assert.equal(view.previewSummary.value, null)
  assert.equal(view.previewTimeline.value, null)
  assert.match(source, /@click="openDetails\(match.gameId\)"/)
  assert.match(source, /<MatchPreviewer /)
})

test('unrelated, stale and failed detail responses cannot show a different match or player', async () => {
  const view = mount()
  view.requests[0].reply([game(2)])
  await flush()
  for (const data of [game(3), game(2, 'PEER'), null]) {
    const pending = view.openDetails(2)
    if (data) view.games.at(-1).reply(data)
    else view.games.at(-1).reject(new Error('unavailable'))
    await pending
    assert.equal(view.loadingSummary.value, false)
    assert.equal(view.previewSummary.value, null)
  }
  const pending = view.openDetails(2)
  view.client.summoner.me.puuid = 'NEW'
  view.notify()
  assert.equal(view.games.at(-1).signal.aborted, true)
  view.games.at(-1).reply(game(2))
  await pending
  assert.equal(view.previewSummary.value, null)
  assert.equal(view.selectedId.value, null)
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
  assert.equal(view.selectedId.value, 1)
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
