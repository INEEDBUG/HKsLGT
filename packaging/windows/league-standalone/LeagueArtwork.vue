<template>
  <button class="pill artwork" :data-scene="active.id" :aria-expanded="open"
    :aria-label="english ? 'Change background' : '更换背景'" :title="active.label" @click="toggle(true)">
    <slot /><span>{{ active.label }}</span>
  </button>
  <NModal :show="open" @update:show="toggle">
    <!-- vueuc's focus trap requires the modal's root element to be a div. -->
    <div class="art-picker" role="dialog" aria-modal="true" :aria-label="english ? 'Background' : '背景插画'">
      <div class="art-heading">
        <strong>{{ english ? 'Background' : '背景插画' }}</strong>
        <div class="art-modes">
          <button v-for="mode in modes" :key="mode" :aria-pressed="editing === mode" @click="edit(mode)">
            {{ mode === 'light' ? (english ? 'Light' : '浅色') : (english ? 'Dark' : '深色') }}
          </button>
        </div>
        <button class="close" :aria-label="english ? 'Close' : '关闭'" @click="toggle(false)">×</button>
      </div>
      <div class="art-preview">
        <img :src="preview.url" alt="">
        <strong>{{ preview.label }}</strong>
      </div>
      <div class="art-presets">
        <button v-for="option in presets" :key="option.id" :aria-pressed="option.id === preview.id"
          :title="option.label" @click="selectPreset(option)">
          <img :src="option.url" alt="">{{ option.short }}
        </button>
      </div>
      <NSelect filterable :options="heroes" :value="hero" :loading="busy === 'heroes'"
        :placeholder="english ? 'Search champions' : '搜索英雄名称或称号'"
        @update:show="loadHeroes" @update:value="loadSkins" />
      <NSelect v-if="hero" filterable :options="skins" :value="skin" :loading="busy === 'skins'"
        :placeholder="english ? 'Choose a skin' : '选择皮肤插画'" @update:value="loadPicture" />
      <div class="art-note" role="status">
        <span v-if="error" class="art-error">{{ error }}</span>
        <span v-else-if="busy">{{ english ? 'Loading…' : '正在加载…' }}</span>
        <span v-else>{{ english ? 'Online gallery or local JPG, PNG, WebP · Up to 4 MB' : '国服皮肤图库 · 本地 JPG、PNG、WebP 最多 4 MB' }}</span>
      </div>
      <label class="art-reduce">{{ english ? 'Reduce transparency' : '降低透明度' }}
        <NSwitch size="small" :value="reduce" @update:value="emit('update:reduce', $event)" />
      </label>
      <div class="art-actions">
        <input ref="file" type="file" accept="image/jpeg,image/png,image/webp" hidden @change="importPicture">
        <NButton round secondary @click="file?.click()">{{ english ? 'Local image' : '本地图片' }}</NButton>
        <NButton round type="primary" :disabled="!!busy || !!error || saving || preview === saved[editing]" @click="apply">
          {{ editing === 'light' ? (english ? 'Apply to light' : '应用到浅色') : (english ? 'Apply to dark' : '应用到深色') }}
        </NButton>
      </div>
    </div>
  </NModal>
</template>

<script setup lang="ts">
import { computed, nextTick, onDeactivated, onUnmounted, ref, shallowReactive, shallowRef, watchEffect } from 'vue'
import { NButton, NModal, NSelect, NSwitch, useMessage } from 'naive-ui'
import kindred from './backgrounds/Kindred_3.jpg'
import ahri from './backgrounds/Ahri_27.jpg'
import aurora from './backgrounds/Aurora_0.jpg'
import {
  builtInId, decodeWallpaper, fetchHeroes, fetchSkins, fetchSplash, wallpaper,
  type BuiltIn, type Mode, type Option, type Wallpaper
} from './skin-art'

const props = defineProps<{ theme: Mode; english: boolean; reduce: boolean }>()
const emit = defineEmits<{ 'update:reduce': [value: boolean] }>()
const message = useMessage()
const modes = ['light', 'dark'] as const
const presets = computed(() => [
  { id: 'kindred', url: kindred, short: props.english ? 'Kindred' : '千珏', label: props.english ? 'Spirit Blossom Kindred' : '灵魂莲华 · 千珏' },
  { id: 'ahri', url: ahri, short: props.english ? 'Ahri' : '阿狸', label: props.english ? 'Spirit Blossom Ahri' : '灵魂莲华 · 阿狸' },
  { id: 'aurora', url: aurora, short: props.english ? 'Aurora' : '阿萝拉', label: props.english ? 'Aurora' : '双界灵兔 · 阿萝拉' }
] as const)
type Scene = { id: BuiltIn; url: string; label: string } | { id: 'custom'; url: string; label: string; image: Blob }
const preset = (id: BuiltIn) => presets.value.find(p => p.id === id)!
let legacy: string | null = null
try { legacy = localStorage.getItem('hkslgt.overview.scene') } catch { /* use the original defaults */ }
const saved = shallowReactive<Record<Mode, Scene>>({
  light: preset(builtInId('light', legacy)), dark: preset(builtInId('dark', legacy))
})
const active = computed(() => saved[props.theme])
const open = ref(false)
const editing = ref<Mode>(props.theme)
const draft = shallowRef<Scene>()
const preview = computed(() => draft.value ?? saved[editing.value])
const heroes = shallowRef<Option[]>([])
const skins = shallowRef<Option[]>([])
const hero = ref<string | null>(null)
const skin = ref<string | null>(null)
const busy = ref('')
const saving = ref(false)
const error = ref('')
const file = ref<HTMLInputElement>()
let task: AbortController | undefined
let disposed = false

// The frame paints across the sidebar and overview. Publish only decoded local blob URLs.
watchEffect(() => {
  const style = document.documentElement.style
  if (active.value.id === 'custom') style.setProperty('--hk-custom-art', 'url("' + active.value.url + '")')
  else style.removeProperty('--hk-custom-art')
})
function release(scene?: Scene) {
  if (scene?.id === 'custom') URL.revokeObjectURL(scene.url)
}

async function restore(mode: Mode) {
  const initial = saved[mode]
  try {
    const entry = await wallpaper(mode)
    if (!entry) return
    const scene: Scene = entry.id === 'custom'
      ? { id: 'custom', image: entry.image, label: entry.name, url: await decodeWallpaper(entry.image) }
      : preset(builtInId(mode, entry.id))
    if (disposed || saved[mode] !== initial) release(scene)
    else saved[mode] = scene
  } catch {
    if (!disposed) message.warning(props.english ? 'Background unavailable. Using a preset.' : '无法读取保存的背景，已使用内置插画。')
  }
}
modes.forEach(restore)

function clearDraft() {
  task?.abort()
  task = undefined
  busy.value = error.value = ''
  release(draft.value)
  draft.value = undefined
  skin.value = null
}
function edit(mode: Mode) {
  clearDraft()
  hero.value = null
  skins.value = []
  editing.value = mode
}
function toggle(value: boolean) {
  edit(props.theme)
  open.value = value
}
function selectPreset(item: Scene) {
  edit(editing.value)
  draft.value = item
}
onDeactivated(() => toggle(false))
onUnmounted(() => {
  disposed = true
  clearDraft()
  modes.forEach(mode => release(saved[mode]))
  document.documentElement.style.removeProperty('--hk-custom-art')
})

// Each choice cancels the previous request. Decoding can outlive cancellation.
async function load(kind: string, run: (signal: AbortSignal) => Promise<void>) {
  task?.abort()
  const request = new AbortController()
  task = request
  busy.value = kind
  error.value = ''
  const timeout = window.setTimeout(() => request.abort(), 12000)
  try {
    await run(request.signal)
    request.signal.throwIfAborted()
  } catch {
    if (task !== request) return
    error.value = kind === 'file'
      ? (props.english ? 'Use a valid image up to 4 MB and 4096 px per side.' : '请选择 4 MB 以内、每边不超过 4096 像素的有效图片。')
      : (props.english ? 'Could not load. Try again or use a local file.' : '加载失败，请重试或选择本地图片。')
    if (kind === 'skins') hero.value = null
    if (kind === 'image') skin.value = null
  } finally {
    clearTimeout(timeout)
    if (task === request) {
      task = undefined
      busy.value = ''
    }
  }
}
function loadHeroes(show: boolean) {
  if (!show || heroes.value.length || busy.value === 'heroes') return
  return load('heroes', async signal => {
    const rows = await fetchHeroes(signal)
    signal.throwIfAborted()
    if (!rows.length) throw new Error('Empty champion list')
    heroes.value = rows
  })
}
function loadSkins(id: string) {
  clearDraft()
  hero.value = id
  skins.value = []
  return load('skins', async signal => {
    const rows = await fetchSkins(id, signal)
    signal.throwIfAborted()
    if (!rows.length) throw new Error('Empty skin list')
    skins.value = rows
  })
}
function loadPicture(source: string | File) {
  clearDraft()
  const local = typeof source !== 'string'
  if (!local) skin.value = source
  return load(local ? 'file' : 'image', async signal => {
    const image = local ? source.slice(0, source.size, source.type) : await fetchSplash(source, signal)
    const label = local ? (props.english ? 'Local image' : '本地图片') : skins.value.find(s => s.value === source)!.label
    const url = await decodeWallpaper(image)
    if (signal.aborted) URL.revokeObjectURL(url)
    else draft.value = { id: 'custom', image, url, label }
  })
}
function importPicture() {
  const image = file.value?.files?.[0]
  if (!image) return
  file.value!.value = ''
  edit(editing.value)
  loadPicture(image)
}
async function apply() {
  if (saving.value || !draft.value || busy.value || error.value) return
  const mode = editing.value
  const scene = draft.value
  const previous = saved[mode]
  draft.value = undefined
  saved[mode] = scene
  saving.value = true
  toggle(false)
  const entry: Wallpaper = scene.id === 'custom'
    ? { id: scene.id, name: scene.label, image: scene.image }
    : { id: scene.id }
  await nextTick()
  release(previous)
  try {
    await wallpaper(mode, entry)
  } catch {
    message.warning(props.english ? 'Applied for this session only.' : '本次生效，未能保存外观。')
  } finally {
    saving.value = false
  }
}
</script>

<style scoped>
.art-picker {
  box-sizing: border-box; width: min(420px, 90vw); max-height: 92vh; overflow: auto;
  display: grid; gap: 12px; padding: 20px; color: var(--hk-ink);
  background: color-mix(in srgb, var(--hk-surface) 91%, transparent);
  border: 1px solid var(--hk-edge); border-radius: 24px;
  backdrop-filter: blur(24px) saturate(1.25);
  box-shadow: 0 22px 72px #060e2640, inset 0 1px 1px #ffffff18;
}
.art-picker button:focus-visible { outline: 2px solid var(--hk-action); }
.close { width: 28px; height: 28px; border: 0; border-radius: 50%; font: 20px/1 system-ui; cursor: pointer; color: inherit; background: #8998ab26; }
.close:hover { background: var(--hk-tint); }
.art-heading strong { flex: 1; font-size: 17px; }
@media (prefers-reduced-transparency: reduce), (forced-colors: active) {
  .art-picker { background: var(--hk-surface); backdrop-filter: none; }
}
.art-heading, .art-reduce, .art-actions, .art-presets, .art-modes { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
.art-heading { font-size: 15px; }
.art-modes { background: #80889b21; padding: 3px; border-radius: 10px; gap: 0; margin-right: 8px; }
.art-modes button, .art-presets button { border: none; cursor: pointer; background: transparent; font: inherit; font-size: 13px; color: inherit; padding: 4px 15px; border-radius: 8px; }
.art-modes [aria-pressed=true] { background: var(--hk-surface); color: var(--hk-ink); box-shadow: 0 1px 4px #10162626; }
.art-preview { position: relative; border-radius: 13px; overflow: hidden; height: clamp(88px, 21vh, 182px); }
.art-preview img, .art-presets img { object-fit: cover; width: 100%; height: 100%; }
.art-preview strong { position: absolute; inset: auto 0 0; padding: 23px 12px 8px; color: white; background: linear-gradient(transparent,#030a19cd); }
.art-presets button { display: flex; align-items: center; justify-content: center; gap: 5px; padding: 4px; flex: 1; background: #8795b614; }
.art-presets img { width: 26px; height: 26px; border-radius: 6px; }
.art-presets [aria-pressed=true] { box-shadow: inset 0 0 0 1.5px var(--hk-action); color: var(--hk-action); }
.art-presets button:hover, .art-modes button:hover { background-color: var(--hk-tint); }
.art-note { font-size: 12px; line-height: 1.45; opacity: .83; }
.art-error { color: var(--hk-loss); }
.art-reduce { padding-block: 7px; border-top: 1px solid var(--hk-line); }
</style>
