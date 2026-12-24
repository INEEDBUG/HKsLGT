const repository = 'INEEDBUG/HKsLGT'
const product = 'maxgamestudio-league'
const feeds = {
  stable: `https://raw.githubusercontent.com/${repository}/updater/league-latest.json`,
  beta: `https://raw.githubusercontent.com/${repository}/updater/league-beta.json`
}

type Channel = keyof typeof feeds
const versionPattern = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-beta\.(0|[1-9]\d*))?$/

function parseVersion(value: string) {
  const match = versionPattern.exec(value)
  if (!match) throw new Error('Invalid League version')
  const numbers = match.slice(1, 4).map(Number)
  const beta = match[4] === undefined ? null : Number(match[4])
  if (!numbers.every(Number.isSafeInteger) || (beta !== null && !Number.isSafeInteger(beta))) {
    throw new Error('Invalid League version')
  }
  return { numbers, beta }
}

function compareVersions(left: ReturnType<typeof parseVersion>, right: ReturnType<typeof parseVersion>) {
  for (let index = 0; index < left.numbers.length; index++) {
    const difference = left.numbers[index] - right.numbers[index]
    if (difference !== 0) return difference
  }
  if (left.beta === right.beta) return 0
  if (left.beta === null) return 1
  if (right.beta === null) return -1
  return left.beta - right.beta
}

export function leagueUpdateFeed(current: string): string {
  return feeds[parseVersion(current).beta === null ? 'stable' : 'beta']
}

export function leagueUpdate(info: unknown, current: string, expectedChannel?: Channel) {
  if (!info || typeof info !== 'object') throw new Error('Invalid League update manifest')
  const { product: manifestProduct, channel, version, tag, url } = info as Record<string, unknown>
  const installed = parseVersion(current)
  if (
    manifestProduct !== product ||
    (channel !== 'beta' && channel !== 'stable') ||
    typeof version !== 'string' ||
    tag !== `league-v${version}` ||
    url !== `https://github.com/${repository}/releases/download/${tag}/MaxGameStudioLeague_${version}_x64-setup.exe`
  ) {
    throw new Error('Invalid League update manifest')
  }
  const remote = parseVersion(version)
  if (channel !== (remote.beta === null ? 'stable' : 'beta') ||
      (expectedChannel !== undefined && channel !== expectedChannel)) {
    throw new Error('Invalid League update channel')
  }
  if (installed.beta === null && remote.beta !== null) {
    if (expectedChannel !== undefined) throw new Error('Invalid League update channel')
    return null
  }
  return compareVersions(remote, installed) > 0 ? { version, url: url as string } : null
}

export async function checkLeagueUpdate(current: string, request: typeof fetch = fetch) {
  const betaEnabled = parseVersion(current).beta !== null
  async function readFeed(channel: Channel) {
    const response = await request(feeds[channel], {
      cache: 'no-store', credentials: 'omit', redirect: 'error', signal: AbortSignal.timeout(6000)
    })
    // Either channel can have no published release yet during the transition.
    if (betaEnabled && response.status === 404) return undefined
    if (!response.ok) throw new Error('League manifest unavailable')
    return leagueUpdate(await response.json(), current, channel)
  }

  if (!betaEnabled) return (await readFeed('stable')) ?? null
  const results = await Promise.allSettled([readFeed('stable'), readFeed('beta')])
  let newest: ReturnType<typeof leagueUpdate> = null
  let checkedPublishedFeed = false
  let failure: PromiseRejectedResult | undefined
  for (const result of results) {
    if (result.status === 'rejected') {
      failure ??= result
    } else if (result.value !== undefined) {
      checkedPublishedFeed = true
      const offer = result.value
      if (offer && (!newest || compareVersions(parseVersion(offer.version), parseVersion(newest.version)) > 0)) {
        newest = offer
      }
    }
  }
  if (newest || (checkedPublishedFeed && !failure)) return newest
  throw failure?.reason ?? new Error('League manifest unavailable')
}
