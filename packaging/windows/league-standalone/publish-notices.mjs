import { execFileSync } from 'node:child_process'
import { createPublicKey, verify } from 'node:crypto'
import { readFileSync, realpathSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { canonicalPayload, formatFeed } from './sign-notices.mjs'

const repo = fileURLToPath(new URL('../../../', import.meta.url))
const ref = 'refs/heads/announcements'
const remote = 'https://github.com/INEEDBUG/HKsLGT.git'
const channels = ['beta', 'stable']

export function verifyFeed(bytes, channel, publicKey) {
  if (bytes.length > 65536) throw new Error('Feed exceeds 64 KiB.')
  const { payload, signature } = JSON.parse(bytes)
  const data = canonicalPayload(payload, channel)
  if (!formatFeed(data, signature).equals(bytes)) throw new Error('Use the original output of sign-notices.ps1.')
  const key = Buffer.from(publicKey, 'base64')
  if (key.length !== 65 || key[0] !== 4) throw new Error('Invalid notice public key.')
  const verifier = createPublicKey({ format: 'jwk', key: {
    kty: 'EC', crv: 'P-256', x: key.subarray(1, 33).toString('base64url'), y: key.subarray(33).toString('base64url')
  } })
  if (!verify('sha256', Buffer.from(JSON.stringify(data)), { key: verifier, dsaEncoding: 'ieee-p1363' },
    Buffer.from(signature, 'base64'))) throw new Error('Unverified feed.')
  return data
}

export function changes(before, after) {
  if (before.channel !== after.channel || after.revision !== before.revision + 1) {
    throw new Error('Use the latest version of this channel and increment its feed revision by one.')
  }
  const prior = new Map(before.notices.map(n => [n.id, n]))
  const result = []
  for (const n of after.notices) {
    const old = prior.get(n.id)
    prior.delete(n.id)
    if (old && JSON.stringify(n) === JSON.stringify(old)) continue
    if (old && n.revision <= old.revision) throw new Error('Increment the modified notice revision for ' + n.id)
    result.push((old ? 'Update ' : 'Add ') + n.id)
  }
  for (const id of prior.keys()) result.push('Withdraw ' + id)
  if (!result.length) throw new Error('No announcement changes.')
  return result
}

function git(args, input) {
  return execFileSync('git', args, { cwd: repo, windowsHide: true, input, maxBuffer: 1024 * 1024,
    env: { ...process.env, GIT_AUTHOR_NAME: 'INEEDBUG', GIT_AUTHOR_EMAIL: 'INEEDBUG@users.noreply.github.com',
      GIT_COMMITTER_NAME: 'INEEDBUG', GIT_COMMITTER_EMAIL: 'INEEDBUG@users.noreply.github.com' } })
}

function publish([channel, file, flag, ...extra]) {
  if (!channels.includes(channel) || !file || (flag !== undefined && flag !== '--publish') || extra.length) {
    throw new Error('Usage: node publish-notices.mjs beta|stable signed.json [--publish]')
  }
  const text = (...args) => git(args).toString().trim()
  for (const mode of [[], ['--push']]) {
    if (text('remote', 'get-url', ...mode, '--all', 'origin') !== remote) throw new Error('Unexpected origin.')
  }
  const key = readFileSync(new URL('../../../rust/league-desktop/notice.pub', import.meta.url), 'utf8')
  const bytes = readFileSync(file)
  const after = verifyFeed(bytes, channel, key)
  const head = () => text('ls-remote', '--exit-code', '--refs', 'origin', ref).split('\t')[0]
  const parent = head()
  if (!/^[a-f0-9]{40}$/.test(parent)) throw new Error('Invalid remote revision.')
  git(['fetch', '--quiet', '--no-write-fetch-head', '--no-tags', '--no-recurse-submodules', 'origin', parent])
  if (text('ls-tree', '--name-only', parent) !== 'beta.json\nstable.json') throw new Error('Unexpected announcement tree.')
  const before = verifyFeed(git(['show', parent + ':' + channel + '.json']), channel, key)
  const summary = changes(before, after)
  console.log(channel, before.revision, '->', after.revision, summary)
  console.log(JSON.stringify(after.notices, null, 2))
  if (!flag) return console.log('Preview only. Review the full public content before using --publish.')

  const blob = git(['hash-object', '-w', '--stdin'], bytes).toString().trim()
  const entries = channels.map(name => {
    const id = name === channel ? blob : text('rev-parse', parent + ':' + name + '.json')
    return '100644 blob ' + id + '\t' + name + '.json\n'
  })
  const tree = git(['mktree'], entries.join('')).toString().trim()
  if (text('diff', '--name-only', parent, tree) !== channel + '.json') throw new Error('Unexpected outgoing files.')
  const commit = text('commit-tree', tree, '-p', parent, '-m', 'Update ' + channel + ' notices (revision ' + after.revision + ')')
  git(['-c', 'push.followTags=false', 'push', '--porcelain', 'origin', commit + ':' + ref])
  if (head() !== commit) throw new Error('Remote revision changed. Check the branch before retrying.')
  console.log('Published', commit)
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    publish(process.argv.slice(2))
  } catch (error) {
    console.error(error.message)
    process.exitCode = 1
  }
}
