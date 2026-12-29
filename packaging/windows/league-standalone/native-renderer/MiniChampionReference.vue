<template>
  <button ref="trigger" type="button" class="reference-entry" aria-haspopup="dialog" :aria-label="labels.title"
    @click.stop="open">
    <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true">
      <circle cx="6.5" cy="6.5" r="4.5" /><path d="m10 10 4 4" stroke-linecap="round" />
    </svg>
    {{ chinese ? labels.title : 'Info' }}
  </button>
  <dialog
    ref="dialog"
    class="reference-dialog"
    :aria-labelledby="titleId"
    @cancel.prevent="close()"
    @keydown.stop="handleKeydown"
    @keyup.stop
    @click.stop
    @contextmenu.stop
  >
    <div class="reference-heading">
      <h2 :id="titleId">{{ labels.title }}</h2>
      <button type="button" class="reference-button" @click="close()">{{ labels.close }}</button>
    </div>
    <input ref="search" v-model="query" type="search" class="reference-search" :aria-label="labels.search"
      :placeholder="labels.search" maxlength="80" />
    <label class="reference-filter">
      <input v-model="onlyFavorites" type="checkbox" /> {{ labels.onlyFavorites }}
    </label>
    <p v-if="storageIssue" class="reference-alert" role="alert">{{ labels[storageIssue] }}</p>
    <p v-if="!rows.length" class="reference-empty" role="status">{{ labels.empty }}</p>
    <p v-else-if="!visibleRows.length" class="reference-empty" role="status">
      {{ onlyFavorites && !query.trim() ? labels.noFavorites : labels.notFound }}
    </p>
    <ul v-else class="reference-list">
      <li v-for="row in visibleRows" :key="row.id" class="reference-row">
        <div class="reference-info">
          <strong>{{ row.name }}</strong>
          <span v-if="row.alias && row.alias.toLowerCase() !== row.name.toLowerCase()" class="reference-alias">
            {{ row.alias }}
          </span>
          <p>{{ row.origins.map(source => labels[source]).join(' / ') }} · {{ labels[row.availability] }}</p>
          <p>{{ row.roles.length ? row.roles.join(' / ') : labels.noRoles }}</p>
        </div>
        <button type="button" class="reference-button reference-star" :data-reference-favorite="row.id"
          :aria-label="labels.favorite + ' · ' + row.name" :aria-pressed="favorites.includes(row.id)"
          :title="favorites.includes(row.id) ? labels.removeFavorite : labels.addFavorite"
          :disabled="storageIssue === 'loadFailed'" @click="toggleFavorite(row.id)">
          <span aria-hidden="true">{{ favorites.includes(row.id) ? '★' : '☆' }}</span>
        </button>
      </li>
    </ul>
  </dialog>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onDeactivated, ref, useId, watch } from 'vue'
import type { AuxView } from 'virtual:mgs-league-mini-activity'

type ChampionData = { name?: string | null; alias?: string | null; roles?: string[] | null }
type Origin = 'self' | 'candidate' | 'bench'
type Availability = 'current' | 'available' | 'unavailable' | 'unknown'

const props = defineProps<{
  view: AuxView | null
  champions: Record<number, ChampionData>
  canChoose: (id: number) => boolean
  chinese: boolean
}>()
const titleId = useId()
const trigger = ref<HTMLButtonElement | null>(null)
const dialog = ref<HTMLDialogElement | null>(null)
const search = ref<HTMLInputElement | null>(null)
const query = ref('')
const onlyFavorites = ref(false)
const favorites = ref<number[]>([])
const storageIssue = ref<'loadFailed' | 'saveFailed' | 'limitReached' | null>(null)
const storageKey = 'hkslgt.mini.champion-favorites.v1'
const favoriteLimit = 256

const labels = computed(() => props.chinese ? {
  title: '英雄资料', close: '关闭', search: '搜索英雄名、英文别名或角色',
  empty: '暂未收到当前选人的英雄资料。', notFound: '没有匹配的英雄。',
  onlyFavorites: '只看本机常用', noFavorites: '当前英雄没有本机常用标记。',
  self: '本人', candidate: '初选候选', bench: '备战席',
  current: '当前英雄', available: '可选', unavailable: '暂不可选', unknown: '可选状态待确认',
  noRoles: '角色未知', favorite: '本机常用', addFavorite: '标记为本机常用',
  removeFavorite: '取消本机常用标记', unnamed: '英雄',
  loadFailed: '无法读取本机常用标记。', saveFailed: '无法保存常用标记，请重试。',
  limitReached: '常用标记已满，请先取消一项。'
} : {
  title: 'Champion info', close: 'Close', search: 'Search by name, alias, or role',
  empty: 'Champion info for this draft is unavailable.', notFound: 'No matching champions.',
  onlyFavorites: 'Local favorites only', noFavorites: 'No local favorites among these champions.',
  self: 'You', candidate: 'Initial choice', bench: 'Bench',
  current: 'Current champion', available: 'Available', unavailable: 'Unavailable', unknown: 'Availability unconfirmed',
  noRoles: 'Role unknown', favorite: 'Local favorite', addFavorite: 'Add to local favorites',
  removeFavorite: 'Remove from local favorites', unnamed: 'Champion',
  loadFailed: 'Could not read local favorites.', saveFailed: 'Could not save the favorite. Try again.',
  limitReached: 'Favorites are full. Remove one first.'
})
const roleLabels: Record<string, [string, string]> = {
  assassin: ['刺客', 'Assassin'], fighter: ['战士', 'Fighter'], mage: ['法师', 'Mage'],
  marksman: ['射手', 'Marksman'], support: ['辅助', 'Support'], tank: ['坦克', 'Tank']
}
const draft = computed(() => props.view?.phase === 'ChampSelect' ? props.view : null)

function isChampionId(id: unknown): id is number {
  return typeof id === 'number' && Number.isSafeInteger(id) && id > 0 && id < 100_000
}

function availability(view: AuxView, id: number): Availability {
  if (id === view.championId) return 'current'
  if (props.canChoose(id)) return 'available'
  if (view.pickableChampionIds == null || !view.timerPhase ||
      (view.timerPhase === 'BAN_PICK' && view.subsetChampionIds == null)) return 'unknown'
  return 'unavailable'
}

const rows = computed(() => {
  const view = draft.value
  if (!view) return []

  const candidates = new Set(view.timerPhase === 'BAN_PICK' ? view.subsetChampionIds ?? [] : [])
  const bench = new Set(view.bench)
  // The action grid keeps heroes shared by the two sources in their bench slots.
  const ids = [view.championId, ...[...candidates].filter(id => !bench.has(id)), ...bench]
  return [...new Set(ids.filter(isChampionId))].map(id => {
    const origins: Origin[] = []
    if (id === view.championId) origins.push('self')
    else {
      if (candidates.has(id)) origins.push('candidate')
      if (bench.has(id)) origins.push('bench')
    }
    const data = props.champions[id]
    const roles = (data?.roles ?? []).flatMap(role => {
      const label = roleLabels[role.toLowerCase()]
      return Array.isArray(label) ? [label[props.chinese ? 0 : 1]] : []
    })
    return {
      id,
      origins,
      name: data?.name?.trim() || labels.value.unnamed + ' #' + id,
      alias: data?.alias?.trim() || '',
      roles: [...new Set(roles)],
      availability: availability(view, id)
    }
  })
})

function normalize(text: string) {
  return text.normalize('NFKC').trim().toLowerCase()
}

const visibleRows = computed(() => {
  const needle = normalize(query.value)
  return rows.value.filter(row =>
    (!onlyFavorites.value || favorites.value.includes(row.id)) &&
    (!needle || normalize(row.name).includes(needle) || normalize(row.alias).includes(needle) ||
      row.roles.some(role => normalize(role).includes(needle)))
  )
})

function loadFavorites() {
  try {
    const raw = localStorage.getItem(storageKey)
    if (raw && raw.length > 4096) throw new Error('Favorite data is too large')
    const value: unknown = raw === null ? [] : JSON.parse(raw)
    if (!Array.isArray(value)) throw new Error('Invalid favorites')
    favorites.value = [...new Set(value.filter(isChampionId))].slice(0, favoriteLimit)
    storageIssue.value = null
  } catch {
    favorites.value = []
    storageIssue.value = 'loadFailed'
  }
}

function toggleFavorite(id: number) {
  if (!dialog.value?.open || storageIssue.value === 'loadFailed' ||
      !visibleRows.value.some(row => row.id === id)) return
  const marked = favorites.value.includes(id)
  if (!marked && favorites.value.length >= favoriteLimit) {
    storageIssue.value = 'limitReached'
    return
  }
  const next = marked ? favorites.value.filter(value => value !== id) : [...favorites.value, id]
  try {
    localStorage.setItem(storageKey, JSON.stringify(next))
    favorites.value = next
    storageIssue.value = null
  } catch {
    storageIssue.value = 'saveFailed'
  }
}

function open() {
  const element = dialog.value
  if (!element || element.open || !draft.value) return
  query.value = ''
  onlyFavorites.value = false
  loadFavorites()
  element.showModal()
  search.value?.focus({ preventScroll: true })
}

function close(restoreFocus = true) {
  if (!dialog.value?.open) return
  dialog.value.close()
  if (restoreFocus && trigger.value?.isConnected) trigger.value.focus({ preventScroll: true })
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key !== 'Escape' || event.isComposing || event.keyCode === 229) return
  event.preventDefault()
  close()
}

watch(() => !!draft.value, active => {
  if (!active) close(false)
})
watch(visibleRows, next => {
  if (!dialog.value?.open) return
  const focusedId = document.activeElement?.getAttribute('data-reference-favorite')
  if (focusedId && !next.some(row => String(row.id) === focusedId)) {
    search.value?.focus({ preventScroll: true })
  }
})
onDeactivated(() => close(false))
onBeforeUnmount(() => close(false))
</script>

<style scoped>
.reference-entry, .reference-button, .reference-search {
  min-height: 30px;
  border: 1px solid var(--mini-edge);
  border-radius: var(--mini-control-radius);
  background: var(--mini-solid-fill);
  color: var(--mini-ink);
  font-size: 12px;
}
.reference-entry {
  display: inline-flex;
  align-items: center;
  flex: none;
  gap: 4px;
  margin-right: auto;
  padding: 2px 7px;
  min-height: 26px;
  background: var(--mini-accent-fill);
  color: var(--mini-accent);
  cursor: pointer;
}
.reference-button { padding-inline: 8px; cursor: pointer; }
.reference-entry:hover, .reference-button:hover:not(:disabled) { background: var(--mini-solid-hover); }
.reference-button:disabled { color: var(--mini-muted); cursor: not-allowed; }
.reference-entry:focus-visible, .reference-button:focus-visible, .reference-search:focus-visible {
  outline: 2px solid var(--mini-accent);
  outline-offset: 2px;
}
.reference-dialog {
  position: fixed;
  inset: 0;
  width: min(320px, calc(100% - 20px));
  height: min(480px, calc(100% - 20px));
  max-height: none;
  box-sizing: border-box;
  margin: auto;
  padding: 12px;
  overflow: hidden;
  border: 1px solid var(--mini-edge);
  border-top-color: var(--mini-rim);
  border-radius: var(--mini-card-radius);
  background: linear-gradient(150deg, var(--mini-reflection), transparent 42%), var(--mini-paper);
  box-shadow: inset 0 1px var(--mini-reflection), 0 8px 24px var(--mini-shadow);
  color: var(--mini-ink);
  -webkit-app-region: no-drag;
}
.reference-dialog[open] { display: flex; flex-direction: column; gap: 8px; }
.reference-dialog::backdrop { background: #101c3178; }
.reference-heading { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.reference-heading h2 { margin: 0; font-size: 15px; font-weight: 650; }
.reference-search {
  box-sizing: border-box;
  padding-inline: 8px;
  width: 100%;
  background: var(--mini-paper);
}
.reference-search::placeholder { color: var(--mini-muted); }
.reference-filter { display: flex; align-items: center; gap: 5px; color: var(--mini-muted); font-size: 12px; }
.reference-filter input { accent-color: var(--mini-accent); }
.reference-list { min-height: 0; margin: 0; padding: 0 3px 0 0; overflow-y: auto; list-style: none; }
.reference-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 2px;
  border-bottom: 1px solid var(--mini-edge);
}
.reference-row:last-child { border-bottom: 0; }
.reference-info { min-width: 0; overflow-wrap: anywhere; font-size: 13px; }
.reference-info p, .reference-empty, .reference-alert { margin: 2px 0 0; font-size: 12px; }
.reference-alias { margin-inline-start: 5px; font-size: 11px; }
.reference-info p, .reference-alias, .reference-empty { color: var(--mini-muted); }
.reference-alert { color: var(--mini-danger); }
.reference-star { min-width: 32px; padding-inline: 4px; font-size: 17px; }
.reference-star[aria-pressed="true"]:not(:disabled) {
  background: var(--mini-accent-fill);
  color: var(--mini-accent);
}

@media (prefers-reduced-transparency: reduce), (prefers-contrast: more), (forced-colors: active) {
  .reference-dialog { background: var(--mini-paper); box-shadow: none; }
}

@media (forced-colors: active) {
  .reference-dialog { border-color: CanvasText; }
  .reference-star[aria-pressed="true"] { border-color: Highlight; }
}
</style>
