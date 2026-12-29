import { closeSync, fstatSync, openSync, readFileSync, readSync, realpathSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const payloadFields = ['schema', 'channel', 'revision', 'notices']
const noticeFields = ['id', 'revision', 'publishedAt', 'expiresAt', 'title', 'body', 'titleEn', 'bodyEn']
const maxTimestamp = 8_640_000_000_000_000
const maxInputBytes = 1024 * 1024
const maxFeedBytes = 65_536
const placeholderSignature = Buffer.alloc(64).toString('base64')

function requireFields(value, fields, label) {
  if (typeof value !== 'object' || value === null || Array.isArray(value) ||
      Object.keys(value).length !== fields.length ||
      fields.some(field => !Object.hasOwn(value, field))) {
    throw new Error(`${label} must contain exactly these fields: ${fields.join(', ')}.`)
  }
}

function requireInteger(value, label, min, max) {
  if (!Number.isSafeInteger(value) || value < min || value > max) {
    throw new Error(`${label} must be an integer between ${min} and ${max}.`)
  }
}

function requireText(value, label, max, isTitle) {
  const forbidden = isTitle
    ? /[\u0000-\u001f\u007f-\u009f\u2028\u2029\p{Surrogate}]/u
    : /[\u0000-\u0009\u000b-\u001f\u007f-\u009f\p{Surrogate}]/u
  if (typeof value !== 'string' || value.length === 0 || [...value].length > max || forbidden.test(value)) {
    throw new Error(`${label} must be plain text between 1 and ${max} characters.`)
  }
}

export function canonicalPayload(payload, channel) {
  if (channel !== 'stable' && channel !== 'beta') {
    throw new Error('Channel must be stable or beta.')
  }
  requireFields(payload, payloadFields, 'Payload')
  if (payload.schema !== 1) {
    throw new Error('Payload schema must be 1.')
  }
  if (payload.channel !== channel) {
    throw new Error('Payload channel must match the selected channel.')
  }
  requireInteger(payload.revision, 'Payload revision', 1, Number.MAX_SAFE_INTEGER)
  if (!Array.isArray(payload.notices) || payload.notices.length > 20) {
    throw new Error('Payload notices must be an array containing at most 20 notices.')
  }

  const ids = new Set()
  const notices = payload.notices.map((notice, index) => {
    const label = `Notice ${index + 1}`
    requireFields(notice, noticeFields, label)
    const { id, revision, publishedAt, expiresAt, title, body, titleEn, bodyEn } = notice
    if (typeof id !== 'string' || !/^[A-Za-z0-9_-]{1,64}$/.test(id)) {
      throw new Error(`${label} id must contain 1 to 64 letters, digits, underscores, or hyphens.`)
    }
    if (ids.has(id)) {
      throw new Error(`${label} id must be unique within the feed.`)
    }
    ids.add(id)
    requireInteger(revision, `${label} revision`, 1, Number.MAX_SAFE_INTEGER)
    requireInteger(publishedAt, `${label} publishedAt`, 1, maxTimestamp)
    requireInteger(expiresAt, `${label} expiresAt`, 0, maxTimestamp)
    if (expiresAt !== 0 && expiresAt <= publishedAt) {
      throw new Error(`${label} expiresAt must be 0 or greater than publishedAt.`)
    }
    requireText(title, `${label} title`, 80, true)
    requireText(body, `${label} body`, 3000, false)
    if (titleEn !== '' || bodyEn !== '') {
      requireText(titleEn, `${label} titleEn`, 80, true)
      requireText(bodyEn, `${label} bodyEn`, 3000, false)
    }
    return { id, revision, publishedAt, expiresAt, title, body, titleEn, bodyEn }
  })

  return { schema: 1, channel, revision: payload.revision, notices }
}

export function formatFeed(payload, signature) {
  const signatureBytes = Buffer.from(signature, 'base64')
  if (signatureBytes.length !== 64 || signatureBytes.toString('base64') !== signature) {
    throw new Error('Expected a 64-byte ECDSA signature in standard base64.')
  }
  const feed = Buffer.from(JSON.stringify({ payload, signature }, null, 2) + '\n', 'utf8')
  if (feed.length > maxFeedBytes) {
    throw new Error(`Signed feed must fit within ${maxFeedBytes} UTF-8 bytes.`)
  }
  return feed
}

function readPayload(inputPath) {
  const file = openSync(inputPath, 'r')
  let data
  try {
    const info = fstatSync(file)
    if (!info.isFile() || info.size > maxInputBytes) {
      throw new Error(`Input must be a JSON file of at most ${maxInputBytes} bytes.`)
    }
    data = Buffer.allocUnsafe(info.size + 1)
    let bytesRead = 0
    while (bytesRead < data.length) {
      const count = readSync(file, data, bytesRead, data.length - bytesRead, null)
      if (count === 0) break
      bytesRead += count
    }
    if (bytesRead !== info.size) {
      throw new Error('Input file size changed while reading.')
    }
    data = data.subarray(0, bytesRead)
  } finally {
    closeSync(file)
  }
  try {
    return JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(data))
  } catch {
    throw new Error('Input file must contain valid UTF-8 JSON.')
  }
}

function run([command, first, second]) {
  if (command === 'prepare') {
    const payload = canonicalPayload(readPayload(second), first)
    formatFeed(payload, placeholderSignature)
    return Buffer.from(JSON.stringify(payload), 'utf8')
  }
  if (command === 'format') {
    const data = Buffer.from(readFileSync(0, 'utf8').trim(), 'base64')
    return formatFeed(JSON.parse(data.toString('utf8')), first)
  }
  throw new Error('Unknown signing step.')
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    process.stdout.write(run(process.argv.slice(2)).toString('base64') + '\n')
  } catch (error) {
    process.stderr.write(error.message + '\n')
    process.exitCode = 1
  }
}
