import { computed, inject, nextTick, onUnmounted, provide, ref, shallowReactive, watchEffect, type InjectionKey } from 'vue'
import { useMessage } from 'naive-ui'
import { useAppCommonStore } from '@renderer-shared/shards/app-common/store'
import kindred from './backgrounds/Kindred_3.jpg'
import ahri from './backgrounds/Ahri_27.jpg'
import aurora from './backgrounds/Aurora_0.jpg'
import { builtInId, decodeWallpaper, wallpaper, type BuiltIn, type Mode, type Wallpaper } from './skin-art'

export type Scene = { id: BuiltIn; url: string; label: string } | { id: 'custom'; url: string; label: string; image: Blob }

export function release(scene?: Scene) {
  if (scene?.id === 'custom') URL.revokeObjectURL(scene.url)
}

// The router may evict the overview. Saved images belong to the main window,
// while the picker owns its unsaved draft.
function createAppearance() {
  const app = useAppCommonStore()
  const english = computed(() => app.settings.locale.startsWith('en'))
  const message = useMessage()
  const modes = ['light', 'dark'] as const
  const presets = computed(() => [
    { id: 'kindred', url: kindred, short: english.value ? 'Kindred' : '千珏', label: english.value ? 'Spirit Blossom Kindred' : '灵魂莲华 · 千珏' },
    { id: 'ahri', url: ahri, short: english.value ? 'Ahri' : '阿狸', label: english.value ? 'Spirit Blossom Ahri' : '灵魂莲华 · 阿狸' },
    { id: 'aurora', url: aurora, short: english.value ? 'Aurora' : '阿萝拉', label: english.value ? 'Aurora' : '双界灵兔 · 阿萝拉' }
  ] as const)
  const preset = (id: BuiltIn) => presets.value.find(p => p.id === id)!
  let legacy: string | null = null
  try { legacy = localStorage.getItem('hkslgt.overview.scene') } catch { /* use the original defaults */ }
  const saved = shallowReactive<Record<Mode, Scene>>({
    light: preset(builtInId('light', legacy)), dark: preset(builtInId('dark', legacy))
  })
  const saving = ref(false)
  let disposed = false

  const reduce = ref(false)
  try {
    reduce.value = localStorage.getItem('hkslgt.overview.reduce') === 'true'
  } catch {
    // A read-only profile still supports in-memory preferences.
  }
  function setReduce(value: boolean) {
    reduce.value = value
    try { localStorage.setItem('hkslgt.overview.reduce', String(value)) }
    catch { message.warning(english.value ? 'Applied for this session only.' : '本次生效，未能保存外观。') }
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
      if (!disposed) message.warning(english.value ? 'Background unavailable. Using a preset.' : '无法读取保存的背景，已使用内置插画。')
    }
  }
  modes.forEach(restore)

  const root = document.documentElement
  watchEffect(() => {
    const scene = saved[app.colorTheme]
    root.dataset.hkScene = scene.id
    root.style.setProperty('--hk-art', 'url("' + scene.url + '")')
    root.classList.toggle('reduce-glass', reduce.value)
  })
  onUnmounted(() => {
    disposed = true
    modes.forEach(mode => release(saved[mode]))
    delete root.dataset.hkScene
    root.style.removeProperty('--hk-art')
    root.classList.remove('reduce-glass')
  })

  async function applyScene(mode: Mode, scene: Scene) {
    const previous = saved[mode]
    saved[mode] = scene
    saving.value = true
    const entry: Wallpaper = scene.id === 'custom'
      ? { id: scene.id, name: scene.label, image: scene.image }
      : { id: scene.id }
    await nextTick()
    release(previous)
    try {
      await wallpaper(mode, entry)
    } catch {
      message.warning(english.value ? 'Applied for this session only.' : '本次生效，未能保存外观。')
    } finally {
      saving.value = false
    }
  }

  return { modes, presets, saved, saving, applyScene, reduce, setReduce }
}

const key: InjectionKey<ReturnType<typeof createAppearance>> = Symbol('league-appearance')

export function provideLeagueAppearance() {
  provide(key, createAppearance())
}

export function useLeagueAppearance() {
  const appearance = inject(key)
  if (!appearance) throw new Error('Missing main window appearance')
  return appearance
}
