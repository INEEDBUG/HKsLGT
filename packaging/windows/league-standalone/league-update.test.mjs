import assert from 'node:assert/strict'
import test from 'node:test'

import { checkLeagueUpdate, leagueUpdate, leagueUpdateFeed } from './league-update.ts'

const version = '1.0.0-beta.2'
const tag = `league-v${version}`
const url = `https://github.com/INEEDBUG/HKsLGT/releases/download/${tag}/MaxGameStudioLeague_${version}_x64-setup.exe`
const release = { product: 'maxgamestudio-league', channel: 'beta', version, tag, url }

test('both channels select their HKsLGT feed and the canonical League asset path', () => {
  assert.equal(leagueUpdateFeed('1.0.0-beta.1'), 'https://raw.githubusercontent.com/INEEDBUG/HKsLGT/updater/league-beta.json')
  assert.equal(leagueUpdateFeed('1.0.0'), 'https://raw.githubusercontent.com/INEEDBUG/HKsLGT/updater/league-latest.json')
  assert.deepEqual(leagueUpdate(release, '1.0.0-beta.1'), { version, url })
  assert.equal(leagueUpdate(release, '1.0.0-beta.2'), null)
  assert.equal(leagueUpdate(release, '1.0.0-beta.3'), null)
  assert.equal(leagueUpdate(release, '1.0.0'), null)
})

test('rejects other products, unscoped tags, unexpected files, and third-party URLs', () => {
  for (const delta of [
    { product: 'maxgamestudio' }, { channel: 'stable' }, { tag: 'v1.0.0-beta.2' },
    { url: url.replace('MaxGameStudioLeague_', 'MaxGameStudio_') },
    { url: url.replace('github.com', 'github.com.example.org') },
    { url: url.replace('/HKsLGT/', '/MaxGameStudio/') },
    { url: url + '?download=1' }, { version: '01.0.0-beta.2' }
  ]) {
    assert.throws(() => leagueUpdate({ ...release, ...delta }, '1.0.0-beta.1'))
  }
})

function stableRelease(version = '1.0.0') {
  const tag = `league-v${version}`
  const url = `https://github.com/INEEDBUG/HKsLGT/releases/download/${tag}/MaxGameStudioLeague_${version}_x64-setup.exe`
  return { ...release, channel: 'stable', version, tag, url }
}

function response(manifest) {
  return Response.json(manifest)
}

function feeds(stable, beta) {
  const calls = []
  const request = async (url, options) => {
    calls.push(url)
    assert.equal(options.cache, 'no-store')
    assert.equal(options.credentials, 'omit')
    assert.equal(options.redirect, 'error')
    assert.ok(options.signal instanceof AbortSignal)
    return (url.endsWith('/league-beta.json') ? beta : stable).clone()
  }
  return { calls, request }
}

test('stable SemVer supersedes even a same-core beta.0, but not newer core versions', () => {
  const { version, url } = stableRelease()
  assert.deepEqual(leagueUpdate(stableRelease(), '1.0.0-beta.0'), { version, url })
  assert.deepEqual(leagueUpdate(stableRelease(), '1.0.0-beta.34'), { version, url })
  assert.equal(leagueUpdate(stableRelease(), '1.0.1-beta.0'), null)
  assert.equal(leagueUpdate(stableRelease(), '1.0.0'), null)
})

test('stable clients request only the stable feed', async () => {
  const stable = stableRelease('1.0.1')
  const { calls, request } = feeds(response(stable), response(release))
  assert.deepEqual(await checkLeagueUpdate('1.0.0', request), {
    version: stable.version, url: stable.url
  })
  assert.deepEqual(calls, [leagueUpdateFeed('1.0.0')])
})

test('beta clients choose the newest eligible release across both feeds', async () => {
  const stable = stableRelease()
  const { calls, request } = feeds(response(stable), response(release))
  assert.deepEqual(await checkLeagueUpdate('1.0.0-beta.1', request), {
    version: stable.version, url: stable.url
  })
  assert.deepEqual(calls, [leagueUpdateFeed('1.0.0'), leagueUpdateFeed('1.0.0-beta.1')])
  assert.deepEqual(await checkLeagueUpdate('1.0.0-beta.1', feeds(
    response(stableRelease('0.9.9')), response(release)
  ).request), { version, url })
  assert.equal(await checkLeagueUpdate('1.0.0-beta.2', feeds(
    response(stableRelease('0.9.9')), response(release)
  ).request), null)
})

test('a missing or unavailable beta feed does not block an eligible stable release', async () => {
  const stable = stableRelease()
  for (const status of [404, 503]) {
    const { request } = feeds(response(stable), new Response(null, { status }))
    assert.deepEqual(await checkLeagueUpdate('1.0.0-beta.34', request), {
      version: stable.version, url: stable.url
    })
  }
  const { request } = feeds(response(stable), new Response(null, { status: 404 }))
  assert.equal(await checkLeagueUpdate('1.0.1-beta.0', request), null)
})

test('rejects valid manifest records delivered from the wrong channel', async () => {
  const { request } = feeds(response(release), response(stableRelease()))
  await assert.rejects(checkLeagueUpdate('1.0.0-beta.1', request), /Invalid League update channel/)
  await assert.rejects(checkLeagueUpdate('0.9.0', request), /Invalid League update channel/)
})
