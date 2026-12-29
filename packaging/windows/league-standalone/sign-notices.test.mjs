import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { generateKeyPairSync, sign, verify } from 'node:crypto'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { fileURLToPath } from 'node:url'

import { canonicalPayload, formatFeed } from './sign-notices.mjs'
import { changes, verifyFeed } from './publish-notices.mjs'

const helper = fileURLToPath(new URL('./sign-notices.mjs', import.meta.url))
const signaturePlaceholder = Buffer.alloc(64).toString('base64')
const notice = {
  bodyEn: 'First line\nSecond line',
  titleEn: 'Announcement',
  body: '第一行\n第二行 \\ "',
  title: '公告 📣',
  expiresAt: 0,
  publishedAt: 1_800_000_000_000,
  revision: 1,
  id: 'first_notice'
}
const payload = { notices: [notice], revision: 3, channel: 'beta', schema: 1 }

test('a publication cannot overwrite the other channel or change a notice without bumping its revision', () => {
  const before = canonicalPayload(payload, 'beta')
  const after = { ...before, revision: 4 }
  assert.throws(() => changes(before, { ...after, channel: 'stable' }), /channel/)
  assert.throws(() => changes(before, { ...after, revision: 5 }), /revision/)
  assert.throws(() => changes(before, after), /No announcement changes/)
  assert.throws(() => changes(before, { ...after, notices: [{ ...notice, title: '更新' }] }), /modified/)
  assert.deepEqual(changes(before, { ...after, notices: [{ ...notice, revision: 2 }] }), ['Update first_notice'])
  assert.deepEqual(changes(before, { ...after, notices: [] }), ['Withdraw first_notice'])
  assert.deepEqual(changes(before, { ...after, notices: [{ ...notice, id: 'new' }] }), ['Add new', 'Withdraw first_notice'])
})

test('uses the specified field order and preserves UTF-8 text, escapes, and line feeds', () => {
  const canonical = JSON.stringify(canonicalPayload(payload, 'beta'))
  const expectedNotice = '{"id":"first_notice","revision":1,"publishedAt":1800000000000,"expiresAt":0,' +
    '"title":"公告 📣","body":"第一行\\n第二行 \\\\ \\"","titleEn":"Announcement","bodyEn":"First line\\nSecond line"}'
  assert.equal(canonical, `{"schema":1,"channel":"beta","revision":3,"notices":[${expectedNotice}]}`)
  assert.deepEqual(canonicalPayload({ ...payload, notices: [] }, 'beta').notices, [])
  assert.equal(canonicalPayload({ ...payload, channel: 'stable' }, 'stable').channel, 'stable')
})

test('requires exact fields, a matching channel, unique safe IDs, and at most twenty notices', () => {
  const { bodyEn, ...incompleteNotice } = notice
  for (const invalid of [
    { ...payload, extra: true },
    { ...payload, schema: 2 },
    { ...payload, channel: 'stable' },
    { ...payload, notices: {} },
    { ...payload, notices: [null] },
    { ...payload, notices: [incompleteNotice] },
    { ...payload, notices: [{ ...notice, extra: true }] },
    { ...payload, notices: [notice, notice] },
    { ...payload, notices: [{ ...notice, id: 'with space' }] },
    { ...payload, notices: [{ ...notice, id: 'trailing-lf\n' }] },
    { ...payload, notices: [{ ...notice, id: 'a'.repeat(65) }] },
    { ...payload, notices: Array.from({ length: 21 }, (_, id) => ({ ...notice, id: String(id) })) }
  ]) {
    assert.throws(() => canonicalPayload(invalid, 'beta'))
  }
})

test('checks safe integer revisions and ordered Unix millisecond timestamps', () => {
  const read = delta => canonicalPayload({ ...payload, notices: [{ ...notice, ...delta }] }, 'beta')
  assert.equal(read({ expiresAt: notice.publishedAt + 1 }).notices[0].expiresAt, notice.publishedAt + 1)
  assert.equal(read({ publishedAt: 8_640_000_000_000_000 }).notices[0].publishedAt, 8_640_000_000_000_000)
  assert.equal(read({ revision: Number.MAX_SAFE_INTEGER }).notices[0].revision, Number.MAX_SAFE_INTEGER)
  for (const invalid of [
    { revision: 0 }, { revision: 1.5 }, { revision: 2 ** 53 },
    { publishedAt: 0 }, { publishedAt: '1800000000000' }, { publishedAt: 8_640_000_000_000_001 },
    { expiresAt: -1 }, { expiresAt: notice.publishedAt - 1 }, { expiresAt: notice.publishedAt }
  ]) {
    assert.throws(() => read(invalid))
  }
  assert.throws(() => canonicalPayload({ ...payload, revision: 2 ** 53 }, 'beta'))
})

test('counts Unicode characters and requires both translations or neither', () => {
  const read = delta => canonicalPayload({ ...payload, notices: [{ ...notice, ...delta }] }, 'beta')
  assert.doesNotThrow(() => read({ title: '📣'.repeat(80), body: '甲'.repeat(3000), titleEn: '', bodyEn: '' }))
  for (const invalid of [
    { title: '' }, { title: '📣'.repeat(81) }, { body: '甲'.repeat(3001) },
    { title: 'line\nline' }, { title: 'line\u2028line' }, { title: 'line\u2029line' },
    { body: 'line\r\nline' }, { body: 'tab\t' }, { body: 'nul\u0000' }, { body: 'control\u0085' },
    { body: '\ud800' }, { titleEn: '' }, { bodyEn: '' }
  ]) {
    assert.throws(() => read(invalid))
  }
})

test('enforces the final UTF-8 byte limit including the trailing LF', () => {
  const notices = Array.from({ length: 8 }, (_, index) => ({
    ...notice, id: String(index), body: index < 7 ? '甲'.repeat(3000) : 'x'
  }))
  const render = () => formatFeed(canonicalPayload({ ...payload, notices }, 'beta'), signaturePlaceholder)
  notices[7].body += 'x'.repeat(65_536 - render().length)
  assert.equal(render().length, 65_536)
  assert.equal(render().at(-1), 0x0a)
  notices[7].body += 'x'
  assert.throws(render, /65536 UTF-8 bytes/)
  assert.throws(() => formatFeed(payload, signaturePlaceholder.slice(0, -2)), /standard base64/)
})

test('prepares and formats a P1363-signed feed without changing the signed bytes', context => {
  const temporary = mkdtempSync(join(tmpdir(), 'hkslgt-notice-test-'))
  context.after(() => rmSync(temporary, { recursive: true, force: true }))
  const input = join(temporary, '原始 公告.json')
  writeFileSync(input, '\ufeff' + JSON.stringify(payload, null, 2))
  const run = (args, input) => spawnSync(process.execPath, [helper, ...args], { encoding: 'utf8', input })
  const prepared = run(['prepare', 'beta', input])
  assert.equal(prepared.status, 0, prepared.stderr)
  const bytes = Buffer.from(prepared.stdout.trim(), 'base64')

  const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'prime256v1' })
  const signature = sign('sha256', bytes, { key: privateKey, dsaEncoding: 'ieee-p1363' })
  const formatted = run(['format', signature.toString('base64')], prepared.stdout)
  assert.equal(formatted.status, 0, formatted.stderr)
  const output = Buffer.from(formatted.stdout, 'base64')
  const envelope = JSON.parse(output)
  assert.equal(output[0], 0x7b)
  assert.equal(output.at(-1), 0x0a)
  assert.deepEqual(Object.keys(envelope), ['payload', 'signature'])
  assert.deepEqual(Buffer.from(JSON.stringify(envelope.payload), 'utf8'), bytes)
  const verifier = { key: publicKey, dsaEncoding: 'ieee-p1363' }
  assert.equal(verify('sha256', bytes, verifier, Buffer.from(envelope.signature, 'base64')), true)
  const { x, y } = publicKey.export({ format: 'jwk' })
  const point = Buffer.concat([Buffer.from([4]), Buffer.from(x, 'base64url'), Buffer.from(y, 'base64url')]).toString('base64')
  assert.deepEqual(verifyFeed(output, 'beta', point), canonicalPayload(payload, 'beta'))
  assert.throws(() => verifyFeed(output, 'stable', point), /channel/)
  assert.throws(() => verifyFeed(Buffer.from(output.toString().replace('公告', '更新')), 'beta', point), /Unverified/)
  assert.throws(() => verifyFeed(Buffer.from(output.toString().replace('{', '{"extra":1,')), 'beta', point), /original/)
  assert.equal(verify('sha256', Buffer.concat([bytes, Buffer.from(' ')]), verifier, signature), false)

  writeFileSync(input, Buffer.from([0xff]))
  const invalid = run(['prepare', 'beta', input])
  assert.equal(invalid.status, 1)
  assert.match(invalid.stderr, /valid UTF-8 JSON/)
  assert.equal(invalid.stdout, '')
})
