import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { stripTypeScriptTypes } from 'node:module'
import test from 'node:test'

const source = readFileSync(new URL('./NativeNotices.vue', import.meta.url), 'utf8')
const script = stripTypeScriptTypes(source.slice(source.indexOf('type Notice ='), source.indexOf('</script>')))
const item = { id: 'one', revision: 1, publishedAt: 1, expiresAt: 0 }
const base = { channel: 'beta', revision: 2, notices: [item], checkedAt: 120000, cacheSaved: true }

function mount(storage = new Map()) {
  let start, stop, focus, interval, boundary, now = 120000
  const requests = []
  const ref = value => ({ value })
  const bindings = {
    ref, shallowRef: ref, computed: get => ({ get value() { return get() } }),
    onMounted(fn) { start = fn }, onBeforeUnmount(fn) { stop = fn },
    useAppCommonStore: () => ({ settings: { locale: 'zh-CN' } }),
    AkariIpcRenderer: {}, useInstance: () => ({
      call(namespace, method, ...args) {
        assert.equal(namespace, 'league-notice-main')
        assert.deepEqual(args, [])
        const request = Promise.withResolvers()
        requests.push({ method, ...request })
        return request.promise
      }
    }),
    Date: class extends Date { static now() { return now } },
    document: { hidden: false },
    window: {
      setInterval(fn, ms) { assert.equal(ms, 900000); interval = fn; return 1 },
      clearInterval() { interval = undefined },
      setTimeout(fn, ms) { boundary = { fn, ms }; return 2 },
      clearTimeout() { boundary = undefined },
      addEventListener(event, fn) { assert.equal(event, 'focus'); focus = fn },
      removeEventListener(event, fn) { assert.equal(event, 'focus'); if (fn === focus) focus = undefined }
    },
    localStorage: { getItem: key => storage.get(key), setItem: (k, v) => storage.set(k, v) }
  }
  const setup = new Function(...Object.keys(bindings), script +
    '\nreturn { failed, loading, visible, unread, expanded, refresh, toggle, show, markRead, storageError, status }')
  return {
    ...setup(...Object.values(bindings)), requests, stop, setTime(t) { now = t },
    get pending() { return { focus, interval, boundary } },
    async boot(cached = base, next = cached) {
      const init = start()
      assert.equal(requests[0].method, 'cached')
      requests[0].resolve(cached)
      await Promise.resolve()
      assert.equal(requests[1].method, 'refresh')
      if (next) requests[1].resolve(next)
      else requests[1].reject(new Error('Unavailable'))
      await init
    }
  }
}

test('read state survives restarts and is scoped to channel, ID and item revision', async () => {
  const storage = new Map()
  const beta = mount(storage)
  await beta.boot()
  beta.show()
  assert.equal(beta.unread.value, 1)
  beta.toggle(item)
  assert.equal(beta.unread.value, 0)
  beta.stop()
  const stable = mount(storage)
  await stable.boot({ ...base, channel: 'stable' })
  assert.equal(stable.unread.value, 1)
  stable.stop()
  const next = mount(storage)
  await next.boot({ ...base, revision: 3 })
  assert.equal(next.unread.value, 0)
  next.toggle(item)
  assert.ok(next.expanded.value)
  const refresh = next.refresh(true)
  next.requests.at(-1).resolve({ ...base, revision: 4, notices: [{ ...item, revision: 2 }] })
  await refresh
  assert.equal(next.expanded.value, '')
  assert.equal(next.unread.value, 1)
  next.stop()
})

test('future and expired announcements do not count, even with mark all read', async () => {
  const ui = mount()
  const future = { ...item, id: 'future', publishedAt: 120030 }
  const open = { ...item, expiresAt: 120055 }
  const old = { ...item, id: 'past', expiresAt: 120000 }
  await ui.boot({ ...base, notices: [open, future, old] })
  assert.deepEqual(ui.visible.value, [open])
  ui.markRead(ui.visible.value)
  ui.toggle(open)
  assert.equal(ui.pending.boundary.ms, 30)
  ui.setTime(120030)
  ui.pending.boundary.fn()
  assert.deepEqual(ui.visible.value, [future, open])
  assert.equal(ui.unread.value, 1)
  ui.setTime(120055)
  ui.pending.boundary.fn()
  assert.deepEqual(ui.visible.value, [future])
  assert.equal(ui.expanded.value, '')
  ui.stop()
})

test('a failed refresh keeps the old feed, retry can withdraw it, timers and concurrent checks are bounded', async () => {
  const ui = mount()
  await ui.boot(base, null)
  assert.match(ui.status.value, /缓存/)
  assert.equal(ui.visible.value.length, 1)
  ui.pending.focus()
  ui.show()
  assert.equal(ui.requests.length, 2)
  const retry = ui.refresh(true)
  ui.pending.focus()
  await ui.refresh(true)
  assert.equal(ui.requests.length, 3)
  ui.requests.at(-1).resolve({ ...base, revision: 3, notices: [] })
  await retry
  assert.equal(ui.failed.value, false)
  assert.equal(ui.unread.value, 0)
  ui.setTime(1020000)
  ui.pending.interval()
  assert.equal(ui.requests.length, 4)
  ui.stop()
  ui.requests.at(-1).resolve(base)
  await Promise.resolve()
  assert.equal(ui.unread.value, 0)
  assert.deepEqual(ui.pending, { focus: undefined, interval: undefined, boundary: undefined })
})

test('cold offline is distinct from an empty feed and temporary read state is reported', async () => {
  const ui = mount({ get() { return 'bad json' }, set() { throw new Error('Read only') } })
  await ui.boot({ ...base, revision: 0, checkedAt: 0, notices: [] }, null)
  assert.match(ui.status.value, /刷新失败/)
  assert.doesNotMatch(ui.status.value, /缓存/)
  const retry = ui.refresh(true)
  ui.requests.at(-1).resolve(base)
  await retry
  ui.toggle(item)
  assert.equal(ui.unread.value, 0)
  assert.equal(ui.storageError.value, true)
  ui.stop()
})
