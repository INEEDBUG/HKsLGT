import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { stripTypeScriptTypes } from 'node:module'
import test from 'node:test'

const source = readFileSync(new URL('../../league-resg/ResgWindowButton.vue', import.meta.url), 'utf8')
const script = stripTypeScriptTypes(source.slice(source.indexOf('type ResgSnapshot'), source.indexOf('</script>')))

function mount() {
  const requests = []
  let change
  const ipc = {
    onEventVue(_, __, callback) { change = callback },
    call(_, method) {
      const { promise, resolve, reject } = Promise.withResolvers()
      requests.push({ method, resolve, reject })
      return promise
    }
  }
  const bindings = {
    computed: get => ({ get value() { return get() } }), reactive: value => value, ref: value => ({ value }),
    useMessage: () => ({}), useTranslation: () => ({ t: key => key.split('.').at(-1) }),
    useInstance: () => ipc, AkariIpcRenderer: {}, defineProps: () => ({ overview: true }),
    onMounted: callback => callback()
  }
  const setup = new Function(...Object.keys(bindings), script + '\nreturn { hint, show, loadSnapshot, canShow }')
  return { ...setup(...Object.values(bindings)), change, requests }
}

const ready = { enabled: true, available: true, status: 'ready' }
const off = { enabled: false, available: false, status: 'disabled' }

test('RESG explains disabled and waiting states, and only sends show when available', async () => {
  const entry = mount()
  assert.equal(entry.hint.value, 'checking')
  entry.requests[0].resolve(off)
  await new Promise(setImmediate)
  assert.equal(entry.hint.value, 'enableFirst')
  await entry.show()
  entry.change({ enabled: true, available: false, status: 'waiting' })
  assert.equal(entry.hint.value, 'needChampion')
  await entry.show()
  assert.equal(entry.requests.length, 1)
  entry.change(ready)
  assert.equal(entry.hint.value, '')
  const pending = entry.show()
  await entry.show()
  assert.deepEqual(entry.requests.map(r => r.method), ['getSnapshot', 'show'])
  entry.change(off)
  entry.requests[1].resolve(ready)
  await pending
  assert.equal(entry.canShow.value, false)
})

test('a status retry cannot override a newer RESG event, and page failures use the existing retry action', async () => {
  const entry = mount()
  entry.requests[0].reject(new Error('offline'))
  await new Promise(setImmediate)
  assert.equal(entry.hint.value, 'readFailed')
  const load = entry.show()
  await entry.show()
  assert.equal(entry.requests.length, 2)
  assert.equal(entry.requests[1].method, 'getSnapshot')
  entry.change({ ...ready, status: 'error' })
  entry.requests[1].reject(new Error('stale'))
  await load
  assert.equal(entry.hint.value, 'pageFailed')
  const retry = entry.show()
  assert.equal(entry.requests[2].method, 'retry')
  entry.requests[2].resolve(ready)
  await retry
  assert.equal(entry.hint.value, '')
})
