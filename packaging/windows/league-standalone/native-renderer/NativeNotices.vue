<template>
  <button type="button" class="notice-bell" aria-haspopup="dialog" :aria-expanded="open"
    :aria-label="bellLabel" :title="bellLabel" @click="show">
    <NIcon :size="16" aria-hidden="true"><Notification /></NIcon>
    <i v-if="unread" class="dot" />
  </button>
  <NModal v-model:show="open" preset="card" role="dialog" :aria-label="heading"
    style="width: min(500px, calc(100vw - 32px))" :bordered="false">
    <template #header>
      <div class="notice-heading">
        {{ heading }}
        <span v-if="feed" class="channel">{{ feed.channel === 'beta' ? 'Beta' : english ? 'Stable' : '正式版' }}</span>
      </div>
    </template>
    <div class="notice-toolbar">
      <span role="status">{{ status }}</span>
      <button v-if="unread" type="button" @click="markRead(visible)">{{ english ? 'Mark all as read' : '全部已读' }}</button>
      <button type="button" :disabled="loading" @click="refresh(true)">{{ failed
        ? english ? 'Retry' : '重试' : english ? 'Refresh' : '刷新' }}</button>
    </div>
    <div v-if="visible.length" class="notice-list">
      <article v-for="item in visible" :key="key(item)">
        <button type="button" :aria-expanded="expanded === key(item)" @click="toggle(item)">
          <span class="notice-title">
            <i v-if="!read.has(key(item))" class="dot" role="img" :aria-label="english ? 'Unread' : '未读'" />
            {{ english && item.titleEn ? item.titleEn : item.title }}
          </span>
          <time :datetime="new Date(item.publishedAt).toISOString()">{{ dateLabel(item.publishedAt) }}</time>
          <NIcon aria-hidden="true"><ChevronDown /></NIcon>
        </button>
        <p v-if="expanded === key(item)">{{ english && item.bodyEn ? item.bodyEn : item.body }}</p>
      </article>
    </div>
    <div v-else class="notice-empty">
      <NIcon :size="28" aria-hidden="true"><Notification /></NIcon>
      {{ !feed?.revision && failed ? english ? 'Could not load announcements' : '暂时无法获取公告'
        : !feed?.revision && loading ? english ? 'Loading announcements…' : '正在获取公告…'
        : english ? 'No announcements for this channel' : '当前通道暂无公告' }}
    </div>
    <small v-if="!feed?.cacheSaved && feed?.revision">{{ english ? 'Offline copy unavailable' : '本次公告未能保存到本机' }}</small>
    <small v-if="storageError">{{ english ? 'Read status is temporary' : '已读状态仅在本次运行中有效' }}</small>
  </NModal>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'
import { NIcon, NModal } from 'naive-ui'
import { ChevronDown, Notification } from '@vicons/carbon'
import { useInstance } from '@renderer-shared/shards'
import { useAppCommonStore } from '@renderer-shared/shards/app-common/store'
import { AkariIpcRenderer } from '@renderer-shared/shards/ipc'

type Notice = {
  id: string
  revision: number
  publishedAt: number
  expiresAt: number
  title: string
  body: string
  titleEn: string
  bodyEn: string
}
type Feed = {
  channel: 'stable' | 'beta'
  revision: number
  notices: Notice[]
  checkedAt: number
  cacheSaved: boolean
}

const ipc = useInstance(AkariIpcRenderer)
const app = useAppCommonStore()
const english = computed(() => app.settings.locale.startsWith('en'))
const heading = computed(() => english.value ? 'Announcements' : '公告')
const open = ref(false)
const feed = shallowRef<Feed>()
const read = shallowRef(new Set<string>())
const storageError = ref(false)
const loading = ref(false)
const failed = ref(false)
const expanded = ref('')
const now = ref(Date.now())
const key = (item: Notice) => item.id + ':' + item.revision
const visible = computed(() => (feed.value?.notices ?? [])
  .filter(n => n.publishedAt <= now.value && (!n.expiresAt || n.expiresAt > now.value))
  .sort((a, b) => b.publishedAt - a.publishedAt))
const unread = computed(() => visible.value.filter(n => !read.value.has(key(n))).length)
const bellLabel = computed(() => !unread.value ? heading.value : english.value
  ? 'Announcements, ' + unread.value + ' unread' : '公告，' + unread.value + ' 条未读')
const dateLabel = (time: number) => new Date(time).toLocaleDateString(english.value ? 'en-US' : 'zh-CN',
  { month: 'short', day: 'numeric', year: 'numeric' })
const status = computed(() => {
  if (loading.value) return english.value ? 'Checking…' : '正在刷新…'
  const checked = feed.value?.checkedAt
  if (!checked) return english.value ? 'Refresh failed' : '刷新失败'
  const time = new Date(checked).toLocaleString(english.value ? 'en-US' : 'zh-CN',
    { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' })
  if (failed.value) return (english.value ? 'Saved copy · ' : '刷新失败，显示缓存 · ') + time
  return (english.value ? 'Checked ' : '上次检查 · ') + time
})

let lastAttempt = 0
let timer: number
let boundary: number
let disposed = false
const storageKey = (channel: string) => 'hkslgt.notices.read.v1.' + channel

function updateTime() {
  window.clearTimeout(boundary)
  now.value = Date.now()
  if (!visible.value.some(n => key(n) === expanded.value)) expanded.value = ''
  const next = Math.min(...(feed.value?.notices ?? [])
    .flatMap(n => [n.publishedAt, n.expiresAt]).filter(t => t > now.value))
  if (next < Infinity) boundary = window.setTimeout(updateTime, Math.min(next - now.value, 2147483647))
}

function accept(next: Feed) {
  if (feed.value?.channel !== next.channel) {
    expanded.value = ''
    read.value = new Set()
    try {
      const stored = JSON.parse(localStorage.getItem(storageKey(next.channel)) ?? '[]')
      if (Array.isArray(stored)) read.value = new Set(stored.filter(k => typeof k === 'string'))
    } catch {
      storageError.value = true
    }
  }
  feed.value = next
  updateTime()
}

function markRead(items: Notice[]) {
  if (!feed.value) return
  const marked = new Set([...read.value, ...items.map(key)])
  read.value = new Set(feed.value.notices.map(key).filter(k => marked.has(k)))
  try {
    localStorage.setItem(storageKey(feed.value.channel), JSON.stringify([...read.value]))
    storageError.value = false
  } catch {
    storageError.value = true
  }
}

function toggle(item: Notice) {
  expanded.value = expanded.value === key(item) ? '' : key(item)
  if (expanded.value && !read.value.has(expanded.value)) markRead([item])
}

async function refresh(force = false) {
  if (disposed || loading.value) return
  updateTime()
  if (!force && now.value >= lastAttempt && now.value - lastAttempt < 60000) return
  lastAttempt = now.value
  loading.value = true
  try {
    const result = await ipc.call<Feed>('league-notice-main', 'refresh')
    if (!disposed) {
      accept(result)
      failed.value = false
    }
  } catch {
    failed.value = true
  } finally {
    loading.value = false
  }
}

function show() {
  expanded.value = ''
  open.value = true
  void refresh()
}

function checkOnFocus() {
  if (!document.hidden) void refresh()
}

onMounted(async () => {
  loading.value = true
  try {
    const cached = await ipc.call<Feed>('league-notice-main', 'cached')
    if (!disposed) accept(cached)
  } catch {
    failed.value = true
  } finally {
    loading.value = false
  }
  if (disposed) return
  window.addEventListener('focus', checkOnFocus)
  timer = window.setInterval(checkOnFocus, 15 * 60000)
  await refresh(true)
})
onBeforeUnmount(() => {
  disposed = true
  window.removeEventListener('focus', checkOnFocus)
  window.clearInterval(timer)
  window.clearTimeout(boundary)
})
</script>

<style scoped>
button { background: none; border: none; color: inherit; font: inherit; padding: 0; cursor: pointer; }
button:focus-visible { outline: 2px solid var(--hk-action); outline-offset: -2px; border-radius: 8px; }
.notice-bell {
  position: relative; display: grid; place-items: center; height: 100%; width: 32px;
  color: var(--hk-ink); -webkit-app-region: no-drag;
}
.notice-bell :deep(.n-icon) { box-sizing: content-box; padding: 4px; border-radius: 8px; }
.notice-bell:hover :deep(.n-icon), article button:hover { background: var(--hk-tint); }
.dot { display: inline-block; width: 7px; height: 7px; border-radius: 50%; background: #ff525f; }
.notice-bell .dot { position: absolute; top: calc(50% - 9px); right: 6px; box-shadow: 0 0 0 1px var(--hk-shelf); }
.notice-heading { font-size: 19px; font-weight: 660; }
.notice-heading, .notice-toolbar, article button { display: flex; align-items: center; gap: 10px; }
.channel { font-weight: 600; border-radius: 99px; background: var(--hk-tint); color: var(--hk-action); font-size: 12px; padding: 2px 10px; }
.notice-toolbar { font-size: 12px; color: var(--hk-muted); margin: 0 0 12px; }
.notice-toolbar span { flex: 1; }
.notice-toolbar button { color: var(--hk-action); padding: 6px 10px; background: var(--hk-hover); border-radius: 8px; }
.notice-toolbar button:hover { text-decoration: underline; }
.notice-toolbar button:disabled { color: inherit; cursor: default; text-decoration: none; }
.notice-list { overflow: auto; max-height: min(450px, 60vh); border-radius: 12px; background: var(--hk-hover); box-shadow: inset 0 0 0 1px var(--hk-line); }
article + article { border-top: 1px solid var(--hk-line); }
article button { width: 100%; padding: 16px; text-align: left; }
article button[aria-expanded=true] { color: var(--hk-action); }
article button[aria-expanded=true] :deep(.n-icon) { transform: rotate(180deg); }
.notice-title { font-weight: 600; flex: 1; min-width: 0; overflow-wrap: anywhere; }
.notice-title .dot { margin: 0 5px 2px 0; }
article p { padding: 0 16px 16px; color: var(--hk-muted); white-space: pre-wrap; overflow-wrap: anywhere; line-height: 1.75; margin: 0; }
time, small { color: var(--hk-muted); font-size: 12px; }
small { display: block; padding-top: 8px; }
.notice-empty { display: grid; justify-items: center; gap: 10px; padding: 36px 0; color: var(--hk-muted); }
</style>
