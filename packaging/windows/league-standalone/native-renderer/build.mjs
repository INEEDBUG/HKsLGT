import { registerLiveCards } from './akari-cards.mjs'
import { readFileSync } from 'node:fs'
import { copyFile, readdir, realpath, stat, writeFile } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { isAbsolute, join, relative, resolve, sep } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { resgDisplayProgram } from '../../league-resg/resg-display.ts'
import { artworkModule, logoComponents, useMitIconImports } from './artwork.mjs'
import { registerChampionPicker } from './champion-picker.mjs'
import { MINI_ACTIVITY_MODULE, MINI_CHAMPION_REFERENCE_MODULE, patchNativeMini } from './mini-renderer.mjs'

const IPC_MODULE = 'virtual:mgs-league-native-ipc'
const IPC_SOURCE = fileURLToPath(new URL('./tauri-ipc.ts', import.meta.url))
const GAME_SHORTCUT_MODULE = 'virtual:mgs-league-game-shortcut'
const GAME_SHORTCUT_COMPONENT = new URL('./NativeGameShortcut.vue', import.meta.url)
const UPDATE_BUTTON_COMPONENT = new URL('./NativeLeagueUpdateButton.vue', import.meta.url)
const NOTICES_MODULE = 'virtual:hkslgt-notices'
const OPGG_COMPANION = new URL('./NativeOpggCompanion.vue', import.meta.url)
const MINI_ACTIVITY = new URL('./native-aux-activity.ts', import.meta.url)
const TOOLBOX_ICON = new URL('./artwork/toolbox.ico', import.meta.url)
const GAME_ART_ORIGIN = 'http://league-art.localhost'
const WINDOW_ENTRIES = {
  main: 'main-window.html',
  aux: 'aux-window.html',
  opgg: 'opgg-window.html'
}

function replaceOnce(source, anchor, replacement, file) {
  const first = source.indexOf(anchor)
  if (first === -1 || source.indexOf(anchor, first + anchor.length) !== -1) {
    throw new Error(`Expected exactly one native renderer patch anchor in ${file}: ${anchor}`)
  }
  return source.slice(0, first) + replacement + source.slice(first + anchor.length)
}

function patchTitlebar(source, id) {
  let code = source.replaceAll('\r\n', '\n')
  for (const [start, end, replacement] of [
    ['    <!-- notice -->', '    <!-- github -->', '    <NativeNotices />\n\n'],
    ['const shouldShowNoticeBadge = computed(', '</script>', '']
  ]) {
    const from = code.indexOf(start)
    const to = code.indexOf(end, from)
    if (from < 0 || to < 0) throw new Error(`Missing notice block in ${id}`)
    code = replaceOnce(code, code.slice(from, to), replacement, id)
  }
  for (const line of [
    "import { useAkariApiStore } from '@renderer-shared/shards/akari-api/store'",
    "import { useSimpleNotificationsStore } from '@main-window/shards/simple-notifications/store'",
    'const aks = useAkariApiStore()', 'const sns = useSimpleNotificationsStore()',
    'const sn = useInstance(SimpleNotificationsRenderer)'
  ]) code = replaceOnce(code, line + '\n', '', id)
  code = replaceOnce(code, "import { SimpleNotificationsRenderer } from '@main-window/shards/simple-notifications'",
    `import NativeNotices from '${NOTICES_MODULE}'`, id)
  return code.replace('Checkmark, Notification', 'Checkmark')
    .replace('NBadge, NButton, NDropdown', 'NDropdown').replace('computed, h, ref', 'computed, h')
}

const IPC_TRANSFORMS = {
  'index.ts': [
    [
      "import { ElectronAPI } from '@electron-toolkit/preload'",
      `import { listenLeagueEvents } from '${IPC_MODULE}'`
    ],
    ["import { IpcRendererEvent } from 'electron'\n", ''],
    [
      `declare global {
  interface Window {
    electron: ElectronAPI
  }
}

`,
      ''
    ],
    ['private _cancelFn: (() => void) | null', 'private _cancelFn: (() => Promise<void>) | null'],
    [
      `  private _dispatchEvent(
    _event: IpcRendererEvent,
    namespace: string,
    eventName: string,
    ...args: any[]
  ) {
    this._eventRegistry.dispatch(_event, namespace, eventName, ...args)
  }

  async onInit() {
    this._cancelFn = window.electron.ipcRenderer.on('akari-event', this._dispatchEvent)
    await window.electron.ipcRenderer.invoke('akariRendererRegister', 'register')
  }

  async onDispose() {
    this._cancelFn?.()
    this._cancelFn = null
    this._eventRegistry.clear()
    await window.electron.ipcRenderer.invoke('akariRendererRegister', 'unregister')
  }`,
      `  private _dispatchEvent(namespace: string, eventName: string, ...args: unknown[]) {
    this._eventRegistry.dispatch(namespace, eventName, ...args)
  }

  async onInit() {
    this._cancelFn = await listenLeagueEvents(this._dispatchEvent)
  }

  async onDispose() {
    const cancel = this._cancelFn
    this._cancelFn = null
    this._eventRegistry.clear()
    await cancel?.()
  }`
    ]
  ],
  'event-registry.ts': [
    ["import type { IpcRendererEvent } from 'electron'\n\n", ''],
    ['dispatch(_event: IpcRendererEvent, namespace:', 'dispatch(namespace:']
  ],
  'call-service.ts': [
    [
      "import { formatError } from '@shared/utils/errors'",
      `import { formatError } from '@shared/utils/errors'
import { invokeLeagueCall } from '${IPC_MODULE}'`
    ],
    [
      `    const result: IpcMainDataType<T> = await window.electron.ipcRenderer.invoke(
      'akariCall',
      namespace,
      fnName,
      ...args
    )`,
      '    const result = await invokeLeagueCall<IpcMainDataType<T>>(namespace, fnName, ...args)'
    ]
  ]
}

const NATIVE_STATE_TRANSFORMS = [
  ['  raw: boolean\n}', '  raw: boolean\n  revision?: number\n}'],
  [
    '  async sync(namespace: string, stateId: string, store: any) {',
    `  async sync(namespace: string, stateId: string, store: any) {
    // Tauri can deliver a state event before the older initial response.
    const revisions = new Map<string, number>()
    const accept = (key: string, revision?: number) => {
      if (revision === undefined) return true
      if (revision < (revisions.get(key) ?? -1)) return false
      revisions.set(key, revision)
      return true
    }
    const decode = (key: string, value: unknown) => {
      const championIds = key === 'currentPickableChampionIds' ||
        key === 'currentBannableChampionIds' || key === 'disabledChampionIds'
      if (namespace === 'league-client-main' && stateId === 'champSelect' && championIds &&
          Array.isArray(value) && value.every(Number.isSafeInteger)) {
        return new Set(value)
      }
      return value
    }`
  ],
  [
    '(path, value, { action, raw }) => {',
    `(path, value, { action, raw, revision }) => {
        if (!accept(path, revision)) return
        value = decode(path, value)`
  ],
  [
    'Object.entries(initial).forEach(([key, { value, config }]) => {',
    `Object.entries(initial).forEach(([key, { value, config }]) => {
      if (!accept(key, config.revision)) return
      value = decode(key, value)`
  ]
]

const DRAG_REGIONS = [
  [
    'src-main-window/components/titlebar/MainWindowTitlebar.vue',
    'class="shard-area"',
    '@mousedown.self.left',
    'main'
  ],
  ['src-main-window/components/titlebar/PlayerTabsTitle.vue', 'class="player-tabs-title"', '@mousedown.self.left', 'main', 'tsx'],
  ['src-main-window/components/sidebar/Sidebar.vue', 'class="app-sidebar__logo"', '@mousedown.left', 'main', 'tsx'],
  [
    'src-aux-window/components/AuxWindowTitlebar.vue',
    'class="flex h-full flex-1 items-center px-2 pt-1 pb-0.5 transition-all"',
    '@mousedown.left',
    'aux'
  ],
  [
    'src-opgg-window/opgg/OpggWindowTitlebar.vue',
    'class="box-border flex h-full flex-1 items-center pt-1 pr-1 pb-0.5 pl-2 transition-all duration-300"',
    '@mousedown.left',
    'opgg'
  ]
]

function nativeRendererPlugin(sourceRoot) {
  const stagedSourcePrefix = sourceRoot.replaceAll('\\', '/') + '/'
  const ipcDirectory = join(sourceRoot, 'src/renderer-shared/shards/ipc').replaceAll('\\', '/')
  const transforms = new Map(
    Object.entries(IPC_TRANSFORMS).map(([file, patches]) => [`${ipcDirectory}/${file}`, patches])
  )
  // Apply the standalone license only to the staged product. Keep the upstream credit distinct.
  transforms.set(`${stagedSourcePrefix}src/renderer/src-main-window/components/settings-modal/AboutPane.vue`, [
    ['value="MIT"', 'value="MITNC-1.0"']
  ])
  const i18n = `${stagedSourcePrefix}src/shared/i18n`
  transforms.set(`${i18n}/zh-CN/renderer/settings.yaml`, [
    [' 是开源软件，专注于提供一些额外的功能，以辅助英雄联盟的游戏体验，其几乎所有实现都依赖',
      ' 是英雄联盟大乱斗工具箱，主要功能依赖 '],
    ['      license: License', '      license: 许可协议'],
    ['© 2026 Hanxven. 本软件为开源软件，遵循 MIT 许可证。',
      'HKsLGT 自有代码采用 MITNC-1.0。LeagueAkari © 2026 Hanxven，采用 MIT 许可。']
  ])
  transforms.set(`${i18n}/en/renderer/settings.yaml`, [
    [' is an open-source software that focuses on providing some additional features to assist the game experience of League of Legends, almost all of its implementations rely on',
      ' is an ARAM toolbox for League of Legends. It communicates with the game client through'],
    ['© 2026 Hanxven. This software is open-source and follows the MIT license.',
      'HKsLGT uses MITNC-1.0 for its own code. LeagueAkari © 2026 Hanxven is licensed under MIT.']
  ])
  transforms.set(`${i18n}/zh-CN/renderer/shell.yaml`, [
    ['为完全开源、免费之软件', '免费提供，自有代码采用 MITNC-1.0']
  ])
  transforms.set(`${i18n}/en/renderer/shell.yaml`, [
    ['**$t(common:appName)i** is entirely open-source and free; all features', '**$t(common:appName)** is available free of charge under MITNC-1.0. All features']
  ])
  const autoGameflow = `${stagedSourcePrefix}src/renderer/src-main-window/views/automation/AutoGameflow.vue`
  const autoMisc = `${stagedSourcePrefix}src/renderer/src-main-window/views/automation/AutoMisc.vue`
  // Restore the upstream controls and use only the native, room-scoped friend state.
  transforms.set(autoGameflow, [
    ["import { computed } from 'vue'", "import { computed, onDeactivated, ref } from 'vue'"],
    ['const invitationStrategiesPopselectArray = computed(() => {', `const showQueuePicker = ref(false)
onDeactivated(() => { showQueuePicker.value = false })

const invitationStrategiesPopselectArray = computed(() => {`],
    ['                :options="queueTypeOptions"', '                v-model:show="showQueuePicker"\n                :options="queueTypeOptions"'],
    ['return Object.keys(store.settings.invitationHandlingStrategies)', 'return Object.keys(store.settings.invitationHandlingStrategies).filter(key => Object.hasOwn(queueTypes.value, key))'],
    ['  const newStrategies: Record<string, string> = {}', `  // Leave preferences for queues outside this application intact.
  const newStrategies: Record<string, string> = Object.fromEntries(
    Object.entries(store.settings.invitationHandlingStrategies).filter(([key]) => !Object.hasOwn(queueTypes.value, key))
  )`],
    ['  for (const strategy of value) {', '  for (const strategy of value) {\n    if (!Object.hasOwn(queueTypes.value, strategy)) continue'],
    [`    RANKED_SOLO_5x5: {
      label: t('queueTypes.RANKED_SOLO_5x5', { ns: 'common' }),
      order: 100
    },
    RANKED_FLEX_SR: {
      label: t('queueTypes.RANKED_FLEX_SR', { ns: 'common' }),
      order: 110
    },
    NORMAL: {
      label: t('queueTypes.NORMAL', { ns: 'common' }),
      order: 200
    },
`, ''],
    [`    },
    CHERRY: {
      label: t('queueTypes.CHERRY', { ns: 'common' }),
      order: 400
    },
    URF: {
      label: t('queueTypes.URF', { ns: 'common' }),
      order: 500
    },
    NORMAL_TFT: {
      label: t('queueTypes.NORMAL_TFT', { ns: 'common' }),
      order: 600
    },
    RANKED_TFT: {
      label: t('queueTypes.RANKED_TFT', { ns: 'common' }),
      order: 610
    },
    RANKED_TFT_TURBO: {
      label: t('queueTypes.RANKED_TFT_TURBO', { ns: 'common' }),
      order: 620
    },
    RANKED_TFT_DOUBLE_UP: {
      label: t('queueTypes.RANKED_TFT_DOUBLE_UP', { ns: 'common' }),
      order: 630
`, ''],
    ['  return Object.entries(store.settings.invitationHandlingStrategies)\n    .map', '  return Object.entries(store.settings.invitationHandlingStrategies)\n    .filter(([key]) => Object.hasOwn(queueTypes.value, key))\n    .map'],
    ["queueTypes[a.queueType] ? queueTypes[a.queueType].order", "queueTypes.value[a.queueType] ? queueTypes.value[a.queueType].order"],
    ["queueTypes[b.queueType] ? queueTypes[b.queueType].order", "queueTypes.value[b.queueType] ? queueTypes.value[b.queueType].order"],
    ['            :label-width="260"\n            align="start"', '            :label-width="260"\n            control-full-line\n            align="start"']
  ])
  transforms.set(`${stagedSourcePrefix}src/shared/i18n/en/renderer/automation.yaml`, [
    ['      label: Reject When Away', '      label: Pause When Away'],
    ['      description: Automatically rejects lobby invitations when the game status is set to Away.',
      '      description: Pauses automatic handling of lobby invitations when the game status is set to Away.']
  ])
  transforms.set(`${stagedSourcePrefix}src/shared/i18n/zh-CN/renderer/automation.yaml`, [
    ['      label: 离开时拒绝邀请', '      label: 离开时暂停处理邀请'],
    ['      description: 当游戏状态为离开时，将拒绝所有房间邀请',
      '      description: 当游戏状态为离开时，暂停自动处理房间邀请']
  ])
  const autoGameflowStore = `${stagedSourcePrefix}src/renderer-shared/shards/auto-gameflow/store.ts`
  transforms.set(autoGameflowStore, [
    ['  const friendsToBeInvited = shallowRef<string[]>([])', `  const friendsToBeInvited = shallowRef<string[]>([])
  const canScheduleInvites = ref(false)
  const friends = shallowRef<{
    puuid: string
    summonerId: number
    gameName: string
    gameTag: string
    icon: number
    availability: string
  }[]>([])`],
    ['    friendsToBeInvited\n', '    friendsToBeInvited,\n    canScheduleInvites,\n    friends\n']
  ])
  const selfHostedData = `${stagedSourcePrefix}src/renderer/src-main-window/shards/self-hosted-lcu-data/index.ts`
  transforms.set(selfHostedData, [
    ["import { watchFriendsUpdate } from './friends-watcher'\n", ''],
    ['    this._setupInAppScope.addSetupFn(() => watchFriendsUpdate())\n', '']
  ])
  transforms.set(autoMisc, [
    ["import { useSelfHostedLcuDataStore } from '@main-window/shards/self-hosted-lcu-data/store'", "import { AkariIpcRenderer } from '@renderer-shared/shards/ipc'"],
    ["import { computed, ref, watchEffect } from 'vue'", "import { computed, onActivated, onDeactivated, ref, watchEffect } from 'vue'"],
    ['const shs = useSelfHostedLcuDataStore()', `const ipc = useInstance(AkariIpcRenderer)
const watchingFriends = ref(false)
let watchRequest = Promise.resolve()
const updateFriendWatch = (active: boolean) => {
  watchingFriends.value = active
  watchRequest = watchRequest.then(async () => {
    try {
      await ipc.call('auto-gameflow-main', 'watchFriends', active)
    } catch {
      if (active && watchingFriends.value) {
        message.error(() => t('automation.misc.autoInvitation.unavailable'))
      }
    }
  })
}

onActivated(() => updateFriendWatch(true))
onDeactivated(() => updateFriendWatch(false))
const invitationPending = ref(false)`],
    ['return shs.friends.toSorted((a, b) => {', 'return (watchingFriends.value && ags.canScheduleInvites ? ags.friends : []).toSorted((a, b) => {'],
    [':disabled="!lcs.isConnected"', ':disabled="!lcs.isConnected || !ags.canScheduleInvites || invitationPending"'],
    ['return lcs.lobby.lobby !== null', 'return ags.canScheduleInvites'],
    [`  const currentList = [...ags.friendsToBeInvited]
  if (isScheduled(puuid)) {
    const newList = currentList.filter((p) => p !== puuid)
    await ag.setFriendsToBeInvited(newList)
  } else {
    const newList = [...currentList, puuid]
    await ag.setFriendsToBeInvited(newList)
  }`, `  if (invitationPending.value || !lcs.isConnected || !ags.canScheduleInvites) return
  invitationPending.value = true
  try {
    const currentList = [...ags.friendsToBeInvited]
    const newList = isScheduled(puuid)
      ? currentList.filter((p) => p !== puuid)
      : [...currentList, puuid]
    await ag.setFriendsToBeInvited(newList)
  } catch {
    message.error(() => t('automation.misc.autoInvitation.unavailable'))
  } finally {
    invitationPending.value = false
  }`]
  ])
  registerChampionPicker(transforms, `${stagedSourcePrefix}src/renderer/src-main-window`)
  const appCommon = join(sourceRoot, 'src/renderer-shared/shards/app-common').replaceAll('\\', '/')
  // The standalone logo has no upstream easter egg. Loading its preference
  // here would block startup on an IPC setting this app never uses.
  transforms.set(`${appCommon}/settings-sync.ts`, [
    ["import type { SettingUtilsRenderer } from '../setting-utils'\n", ''],
    ['APP_COMMON_RENDERER_NAMESPACE, MAIN_SHARD_NAMESPACE', 'MAIN_SHARD_NAMESPACE'],
    ['  settingUtils: SettingUtilsRenderer,\n', ''],
    [
      `  await settingUtils.savedGetterVue(
    APP_COMMON_RENDERER_NAMESPACE,
    'tempAkariSubscriptionInfo',
    () => store.tempAkariSubscriptionInfo,
    (v) => (store.tempAkariSubscriptionInfo = v)
  )

`,
      ''
    ]
  ])
  transforms.set(`${appCommon}/index.ts`, [
    ['syncAppCommonRendererState(this._piniaMobxUtils, this._settingUtils,',
      'syncAppCommonRendererState(this._piniaMobxUtils,'],
    ["return this._settingUtils.set(MAIN_SHARD_NAMESPACE, 'theme', s)",
      `const change = () => this._settingUtils.set(MAIN_SHARD_NAMESPACE, 'theme', s)
    if (!document.startViewTransition || matchMedia('(prefers-reduced-motion: reduce)').matches ||
        !document.querySelector('.app-frame')) return change()
    // Only the explicit theme change is captured, never live match updates.
    return document.startViewTransition(async () => { await change() }).updateCallbackDone`]
  ])
  const piniaSync = join(sourceRoot, 'src/renderer-shared/shards/pinia-mobx-utils/pinia-state-sync.ts')
  transforms.set(piniaSync.replaceAll('\\', '/'), NATIVE_STATE_TRANSFORMS)
  const updateButton = `${stagedSourcePrefix}src/renderer/src-main-window/views/league-overview/LeagueUpdateButton.vue`
  const overview = `${stagedSourcePrefix}src/renderer/src-main-window/views/league-overview/LeagueOverview.vue`
  transforms.set(overview, [
    ['        </section>\n        <section class="overview-panel">', `          <div class="quick-row">
            <span class="tile toolbox-update" aria-hidden="true">
              <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor"
                stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M20 10a8 8 0 0 0-14-3L4 9m0-5v5h5M4 14a8 8 0 0 0 14 3l2-2m0 5v-5h-5" />
              </svg>
            </span>
            <LeagueUpdateButton show-automatic-options />
          </div>
        </section>
        <section class="overview-panel">`],
    ['.quick-row { min-height: var(--hk-row);', '.quick-row { min-height: max(56px, calc(var(--hk-row) * .8));']
  ])
  const resources = join(sourceRoot, 'src/renderer-shared/providers/game-resource/akari.ts')
  const imageComponent = join(sourceRoot, 'src/renderer-shared/components/LcuImage.vue')
  transforms.set(imageComponent.replaceAll('\\', '/'), [
    ['class="lcu-image" @error="handleError"', ':key="url" class="lcu-image" referrerpolicy="no-referrer" @error="handleError"'],
    ['  src?: string\n}>()', `  src?: string
  fallbackKind?: 'item' | 'spell' | 'perk' | 'perk-style'
  fallbackId?: number
}>()`],
    ["import { ref, watchEffect } from 'vue'", `import { computed, shallowRef, watch } from 'vue'
import { useLeagueClientStore } from '@renderer-shared/shards/league-client/store'
import { gameArtFallbacks } from 'virtual:hkslgt-game-art-fallback'`],
    [`const url = ref<string | null>(null)
const resources = useGameResourceProvider()

watchEffect(() => {
  if (!props.src) {
    url.value = null
    return
  }

  url.value = resources.assets.resolve(props.src)
})

const handleError = () => {
  url.value = null
}`, `const resources = useGameResourceProvider()
const client = useLeagueClientStore()
const local = computed(() => props.src ? resources.assets.resolve(props.src) : null)
const failed = shallowRef<string[]>()
watch([local, () => props.fallbackKind, () => props.fallbackId], () => {
  failed.value = undefined
}, { flush: 'sync' })
const url = computed(() => {
  const source = local.value
  if (source && !failed.value?.includes(source)) return source
  return gameArtFallbacks(source, client.gameData.champions, props.fallbackKind, props.fallbackId)
    .find((candidate: string) => !failed.value?.includes(candidate)) ?? null
})
const handleError = (event: Event) => {
  const source = url.value
  // A failed fetch can leave currentSrc empty. The keyed image's src still
  // identifies the attempted URL, including when the prior element is gone.
  const attempted = (event.currentTarget as HTMLImageElement).src
  if (!source || attempted !== new URL(source, document.baseURI).href) return
  failed.value = [...(failed.value ?? []), source]
}`]
  ])
  const widgetDirectory = join(sourceRoot, 'src/renderer-shared/components/widgets')
  const fallbackWidgets = [
    { name: 'ItemDisplay', display: 'itemDisplay', kind: 'item', id: 'itemId', tooltipImage: true },
    { name: 'SummonerSpellDisplay', display: 'spellDisplay', kind: 'spell', id: 'spellId', className: 'spell' },
    { name: 'PerkDisplay', display: 'perkDisplay', kind: 'perk', id: 'perkId', className: 'perk', tooltipImage: true },
    { name: 'PerkstyleDisplay', display: 'perkStyleDisplay', kind: 'perk-style', id: 'perkstyleId', className: 'perkstyle', tooltipImage: true }
  ]
  for (const { name, display, kind, id, className, tooltipImage } of fallbackWidgets) {
    const src = `:src="${display}.iconPath"`
    const fallback = `fallback-kind="${kind}" :fallback-id="${id}"`
    const sizeAttribute = ':style="{ width: `${size}px`, height: `${size}px` }"'
    const placeholder = `  <div
    v-else
    ${sizeAttribute}`
    const appearance = className ? `class="${className}"` : ':class="{ trinket: isTrinket, item: !isTrinket }"'
    const replacements = [
      [`        ${src}`, `        ${src} ${fallback}`],
      [placeholder, `  <LcuImage
    v-else-if="${id} && ${id} > 0"
    v-bind="$attrs"
    ${fallback}
    ${appearance}
    ${sizeAttribute}
  />
${placeholder}`]
    ]
    if (tooltipImage) replacements.push([`class="image" ${src}`, `class="image" ${src} ${fallback}`])
    if (kind === 'item') {
      for (const direction of ['from', 'to']) {
        const child = `:src="componentItem.iconPath"
        v-for="componentItem of itemDisplay.${direction}"`
        replacements.push([child, `fallback-kind="item" :fallback-id="componentItem.id"
        ${child}`])
      }
    }
    transforms.set(join(widgetDirectory, `${name}.vue`).replaceAll('\\', '/'), replacements)
  }
  const gameAssetPaths = join(sourceRoot, 'src/renderer-shared/shards/league-client/game-data-assets.ts')
  transforms.set(gameAssetPaths.replaceAll('\\', '/'), [
    ['export function profileIconUri(iconId: number) {', `export function profileIconUri(iconId: number) {
  if (!Number.isInteger(iconId) || iconId < 0 || iconId > 0xffff_ffff) iconId = 0`]
  ])
  const resolveFromPath = 'akari://league-client${normalizeLcuPath(normalizedSource)}'
  const resolveFromUrl = 'akari://league-client${normalizeLcuPath(`${url.pathname}${url.search}${url.hash}`)}'
  transforms.set(resources.replaceAll('\\', '/'), [
    ['(?:https?:|image:', '(?:https?:|akari:|image:'],
    [resolveFromPath, resolveFromPath.replace('akari://league-client', GAME_ART_ORIGIN)],
    [resolveFromUrl, resolveFromUrl.replace('akari://league-client', GAME_ART_ORIGIN)]
  ])
  const client = join(sourceRoot, 'src/renderer-shared/shards/league-client/index.ts')
  transforms.set(client.replaceAll('\\', '/'), [
    ["import axios from 'axios'", `import axios from 'axios'\nimport { leaguePlayerRead } from '${IPC_MODULE}'`],
    ["import axiosRetry from 'axios-retry'\n", ''],
    ["import { AkariProtocolRenderer } from '../akari-protocol'\n", ''],
    ["baseURL: 'akari://league-client',\n    adapter: 'fetch',", 'adapter: leaguePlayerRead,'],
    ['    @Dep(AkariProtocolRenderer) private readonly _akariProtocol: AkariProtocolRenderer,\n', ''],
    ['    axiosRetry(this.httpClient, {\n      retries: 2\n    })\n    this._akariProtocol.installProxyRequestCancellation(this.httpClient)\n\n', ''],
    ["return new URL(uri, 'akari://league-client').href", `return new URL(uri, '${GAME_ART_ORIGIN}').href`]
  ])
  const playerTab = `${stagedSourcePrefix}src/renderer/src-main-window/views/player-tabs/components/player-tab`
  // The native bridge only permits the verified, read-only mastery endpoint.
  transforms.set(`${playerTab}/data/champion-mastery.ts`, [
    [`const { data } = await lc.api.championMastery.getPlayerChampionMasteryTopN(
        targetPuuid,
        CHAMPION_MASTERY_TOP_COUNT
      )`, 'const { data } = await lc.api.championMastery.getPlayerChampionMastery(targetPuuid)'],
    ['championMastery.value = data', `championMastery.value = {
        masteries: data.slice(0, CHAMPION_MASTERY_TOP_COUNT),
        score: data.reduce((total, row) => total + row.championLevel, 0)
      }`]
  ])
  transforms.set(`${playerTab}/widgets/ChampionMasteryModal.vue`, [
    ['const { puuid, score } = defineProps<{', 'const { puuid, score, rows, playerName } = defineProps<{\n  rows?: Mastery[]\n  playerName?: string'],
    ['class="flex h-[82vh] max-h-190 min-h-130 w-175', 'class="hk-mastery flex h-[82vh] max-h-190 w-175'],
    ["{{ t('playerTabs.championMastery.modalTitle') }}", "{{ t('playerTabs.championMastery.modalTitle') }}<span v-if=\"playerName\"> · {{ playerName }}</span>"],
    [':loading="isRefreshing"', 'v-if="!rows" :loading="isRefreshing"'],
    ['return data.value.toSorted(', 'return rows ?? data.value.toSorted('],
    ['if (isLoading.value) {', 'if (rows || isLoading.value) {'],
    ["  parts.push(\n    t('playerTabs.championMastery.progress', {", "  if (mastery.championPointsSinceLastLevel != null && mastery.championPointsUntilNextLevel != null) parts.push(\n    t('playerTabs.championMastery.progress', {"]
  ])
  transforms.set(`${playerTab}/data/match-history.ts`, [
    ['  page: Ref<MatchHistoryPage | null>\n', '  page: Ref<MatchHistoryPage | null>\n  loadFailed: Ref<boolean>\n'],
    ['  const page = ref<MatchHistoryPage | null>(null)', '  const page = ref<MatchHistoryPage | null>(null)\n  const loadFailed = ref(false)'],
    ['    lcuCompleteGameQueue.clear()\n    isLoading.value = true\n\n    params = {', '    lcuCompleteGameQueue.clear()\n    isLoading.value = true\n    loadFailed.value = false\n\n    params = {'],
    ['    isLoading.value = true\n    const collectPageQueryParams = {', '    isLoading.value = true\n    loadFailed.value = false\n    const collectPageQueryParams = {'],
    ['      log.error(componentName, error)\n    } finally {\n      isLoading.value = false\n      collectState.value = null', '      loadFailed.value = true\n      log.error(componentName, error)\n    } finally {\n      isLoading.value = false\n      collectState.value = null'],
    ['        loadReplayMetadata(page.value.games)\n      }\n    } catch (error: any) {', '        void loadReplayMetadata(page.value.games).catch((error) => log.warn(componentName, error))\n      }\n    } catch (error: any) {\n      loadFailed.value = true'],
    ['            loadReplayMetadata(gamesToAppend)', '            void loadReplayMetadata(gamesToAppend).catch((error) => log.warn(componentName, error))'],
    ['            loadReplayMetadata(completedGamesToAppend)', '            void loadReplayMetadata(completedGamesToAppend).catch((error) => log.warn(componentName, error))'],
    ['  provide(MatchHistoryContextKey, {\n    page,', '  provide(MatchHistoryContextKey, {\n    page,\n    loadFailed,'],
    ['  return {\n    page,\n    filteredGames,', '  return {\n    page,\n    loadFailed,\n    filteredGames,']
  ])
  transforms.set(`${playerTab}/widgets/MatchHistoryList.vue`, [
    ['const {\n  page,\n  isLoading,', 'const {\n  page,\n  loadFailed,\n  isLoading,'],
    [`          rootHasCombinator
            ? t('playerTabs.profile.noFilteredMatchHistory')
            : t('playerTabs.profile.noMatchHistory')`, `          loadFailed
            ? t('playerTabs.profile.failedToLoadMatchHistoryTitle')
            : t(rootHasCombinator ? 'playerTabs.profile.noFilteredMatchHistory' : 'playerTabs.profile.noMatchHistory')`],
    ["        t('playerTabs.profile.noMatchHistory')\n", "        loadFailed ? t('playerTabs.profile.failedToLoadMatchHistoryTitle') : t('playerTabs.profile.noMatchHistory')\n"]
  ])
  const clientToolsDirectory = `${stagedSourcePrefix}src/renderer/src-main-window/views/toolkit/client`
  const clientToolkit = `${clientToolsDirectory}/Client.vue`
  const gameShortcut = `${clientToolsDirectory}/NativeGameShortcut.vue`
  transforms.set(clientToolkit, [
    ["import { resolveNativeInputStatus } from '@renderer-shared/shards/app-common/native-input-status'", "import { AkariIpcRenderer } from '@renderer-shared/shards/ipc'"],
    ["import { computed, reactive, ref, toRaw, useTemplateRef, watch } from 'vue'", "import { computed, onMounted, reactive, ref, toRaw, useTemplateRef, watch } from 'vue'"],
    ["import ShortcutSelector from '@main-window/components/ShortcutSelector.vue'", `import NativeGameShortcut from '${GAME_SHORTCUT_MODULE}'`],
    [`            :label="
              nativeInputRequiresElevation
                ? t('toolkit.client.gameClient.terminateGameClientWithShortcut.labelAdminRequired')
                : t('toolkit.client.gameClient.terminateGameClientWithShortcut.label')
            "`, `            :label="t('toolkit.client.gameClient.terminateGameClientWithShortcut.label')"`],
    [`            :label="
              nativeInputRequiresElevation
                ? t('toolkit.client.gameClient.terminateShortcut.labelAdminRequired')
                : t('toolkit.client.gameClient.terminateShortcut.label')
            "`, `            :label="t('toolkit.client.gameClient.terminateShortcut.label')"`],
    [`            :label="
              adjustWindowRequiresElevation
                ? t('toolkit.client.leagueClientUx.fixWindowMethodAOptions.labelAdminRequired')
                : t('toolkit.client.leagueClientUx.fixWindowMethodAOptions.label')
            "`, `            :label="t('toolkit.client.leagueClientUx.fixWindowMethodAOptions.label')"`],
    [`            <ShortcutSelector
              :target-id="GameClientRenderer.SHORTCUT_ID_TERMINATE_GAME_CLIENT"
              :shortcut-id="gcs.settings.terminateShortcut"
              @update:shortcut-id="(v) => gc.setTerminateShortcut(v)"
            />`, `            <NativeGameShortcut
              :shortcut-id="gcs.settings.terminateShortcut"
              :disabled="!gameHotkeyAvailable"
              :english="english"
              :save="saveGameHotkey"
            />`],
    [`                {{ t('toolkit.client.gameClient.terminateGameClientWithShortcut.description') }}
              </div>
              <div
                v-if="!as.nativeSupport.nativeInput.available"`, `                {{ t('toolkit.client.gameClient.terminateGameClientWithShortcut.description') }}
              </div>
              <div
                v-if="!as.nativeSupport.nativeInput.available || gameHotkeyError"`],
    ['@update:value="(v) => gc.setTerminateGameClientWithShortcut(v)"', '@update:value="toggleGameHotkey"'],
    [`const nativeInputStatus = computed(() =>
  resolveNativeInputStatus(as.nativeSupport.nativeInput, as.isElevated)
)
const nativeInputRequiresElevation = computed(
  () => nativeInputStatus.value === 'requires-elevation'
)
const nativeInputStatusDescription = computed(() => {
  switch (nativeInputStatus.value) {
    case 'unsupported-platform':
      return t('toolkit.client.gameClient.windowsOnlyNativeAddon')
    case 'requires-elevation':
      return t('toolkit.client.gameClient.nativeAddonRequiresAdministrator')
    case 'initialization-failed':
      return t('toolkit.client.gameClient.nativeAddonInitializationFailed')
    default:
      return ''
  }
})

const adjustWindowRequirement = computed(() => as.nativeSupport.adjustLeagueClientWindowSize)
const adjustWindowRequiresElevation = computed(
  () => adjustWindowRequirement.value.requiresElevation && !as.isElevated
)
const adjustLeagueClientWindowSizeSupported = computed(
  () => adjustWindowRequirement.value.available
)
const adjustWindowStatusDescription = computed(() =>
  adjustWindowRequirement.value.availableOnCurrentPlatform
    ? t('toolkit.client.leagueClientUx.fixWindowMethodAOptions.requiresAdministrator')
    : t('toolkit.client.leagueClientUx.fixWindowMethodAOptions.unsupportedCurrentPlatform')
)`, `const english = computed(() => as.settings.locale !== 'zh-CN')
const gameHotkeyAvailable = ref(false)
const gameHotkeyError = ref<string | null>(null)
const adjustLeagueClientWindowSizeSupported = ref(false)
const nativeInputStatusDescription = computed(() =>
  gameHotkeyError.value ||
    (english.value ? 'The Windows shortcut could not be initialized.' : 'Windows 快捷键未能初始化。')
)
const adjustWindowStatusDescription = computed(() =>
  english.value ? 'Window resize is unavailable.' : '暂时无法调整客户端窗口。'
)
const ipc = useInstance(AkariIpcRenderer)
onMounted(async () => {
  try {
    const tools = await ipc.call<{ gameHotkey: boolean; gameHotkeyError?: string; resize: boolean }>('windows-tools-main', 'capabilities')
    gameHotkeyAvailable.value = tools.gameHotkey
    gameHotkeyError.value = tools.gameHotkeyError ?? null
    adjustLeagueClientWindowSizeSupported.value = tools.resize
  } catch {
    message.error(english.value ? 'Could not load Windows tools.' : '无法读取 Windows 工具状态。')
  }
})

async function toggleGameHotkey(enabled: boolean) {
  try {
    await gc.setTerminateGameClientWithShortcut(enabled)
    gameHotkeyError.value = null
  } catch (error: any) {
    message.error(error.message ?? String(error))
  }
}

async function saveGameHotkey(shortcut: string | null) {
  await gc.setTerminateShortcut(shortcut)
  gameHotkeyError.value = null
}`],
    [`        await lc.fixWindowMethodA(toRaw(fixWindowMethodAOptions))
      } catch (error) {
        console.error(error)`, `        await lc.fixWindowMethodA(toRaw(fixWindowMethodAOptions))
        message.success(english.value ? 'Client window resized.' : '已调整客户端窗口。')
      } catch (error: any) {
        message.error(error.message ?? String(error))`]
  ])
  const opggRoot = join(sourceRoot, 'src/renderer/src-opgg-window').replaceAll('\\', '/')
  const opggView = `${opggRoot}/opgg/OpggView.vue`
  const rendererRoot = join(sourceRoot, 'src/renderer')
  const titlebar = `${stagedSourcePrefix}src/renderer/src-main-window/components/titlebar/`
  const miniActivity = join(rendererRoot, 'src-aux-window/native-aux-activity.ts').replaceAll('\\', '/')
  const miniChampionReference = join(rendererRoot, 'src-aux-window/components/MiniChampionReference.vue').replaceAll('\\', '/')
  const opggHtml = join(sourceRoot, 'src/renderer', WINDOW_ENTRIES.opgg).replaceAll('\\', '/')
  transforms.set(`${opggRoot}/App.vue`, [
    ["import { provideOpgg } from './opgg/context'\n", ''],
    ['\nprovideOpgg()\n', '\n']
  ])
  transforms.set(`${opggRoot}/shards/index.ts`, [
    ["import { OpggRenderer } from './opgg'\n", ''],
    ['manager.use(OpggRenderer)\n', '']
  ])
  // WebView2 maps Electron caption regions to native child windows. Animating
  // the player tab's loading icon in that region can stall the Win32 message pump.
  const mainWindow = `${stagedSourcePrefix}src/renderer/src-main-window`
  // The native branch shares the pinned team grid and player widgets.
  const widgets = `${stagedSourcePrefix}src/renderer-shared/components/ongoing-game-panel/widgets`
  transforms.set(`${widgets}/OngoingGameTeam.vue`, [
    ['<span class="mr-3 text-base leading-tight font-bold">', '<slot name="heading"><span class="mr-3 text-base leading-tight font-bold">'],
    ['<TeamTagsArea v-if="puuids.length >= 1" :teamIdentifier="teamIdentifier" />',
      '<TeamTagsArea v-if="puuids.length >= 1" :teamIdentifier="teamIdentifier" /></slot>'],
    ['<PlayerInfoCard\n', '<slot>\n      <PlayerInfoCard\n'],
    [':key="player"\n      />', ':key="player"\n      />\n      </slot>']
  ])
  registerLiveCards(transforms, widgets)
  transforms.set(`${stagedSourcePrefix}src/renderer-shared/components/ongoing-game-panel/OngoingGamePanel.vue`, [
    ['<!-- placeholder panel -->', `<LiveLineup
      v-else-if="liveLineup && ongoingGame.settings.enabled && ongoingGame.isConnected && !ongoingGame.isSpectating"
      :key="league.gameflow.session?.gameData?.gameId"
      :lineup="liveLineup" :english="english"
    />`],
    ["const { t } = useTranslation()", `import { useLeagueClientStore } from '@renderer-shared/shards/league-client/store'
import { useAppCommonStore } from '@renderer-shared/shards/app-common/store'
import { gamePhaseLabel } from '@main-window/views/league-overview/game-phase'
import type { NativeLineup } from '@main-window/views/league-overview/lineup'
import LiveLineup from '@main-window/views/league-overview/LiveLineup.vue'

const { t } = useTranslation()
const league = useLeagueClientStore()
const app = useAppCommonStore()
const liveLineup = computed(() => {
  const { phase, session } = league.gameflow
  if (phase !== 'InProgress' || session?.phase !== phase) return null
  return (session as typeof session & { lineup?: NativeLineup }).lineup
})
const english = computed(() => app.settings.locale.startsWith('en'))`],
    ["{{ t('ongoingGame.panel.noOngoingGame') }}", `<div class="hk-game-status" role="status">
                <strong>{{ gamePhaseLabel(league.gameflow.phase, english) }}</strong>
                <p v-if="league.gameflow.phase === 'InProgress'">{{ english ? 'Waiting for the client to share both teams. This view updates automatically.' : '等待客户端提供阵容数据，收到后自动显示。' }}</p>
                <p v-else>{{ english ? 'Champion roles will appear here during a match.' : '进入对局后，这里会显示双方英雄和职业分布。' }}</p>
              </div>`]
  ])
  transforms.set(`${mainWindow}/components/sidebar/SidebarMenu.vue`, [
    [':data-key="item.key"', `:data-key="item.key"
          role="button"
          :aria-label="item.name"
          :aria-current="currentActiveItem === item.key ? 'page' : undefined"
          :aria-disabled="item.isDisabled"
          :tabindex="item.isDisabled ? -1 : 0"
          @keydown.enter.prevent="!$event.repeat && !item.isDisabled && handleMenuChange(item.key)"
          @keydown.space.prevent="!$event.repeat && !item.isDisabled && handleMenuChange(item.key)"`]
  ])
  transforms.set(`${mainWindow}/components/sidebar/SidebarFixed.vue`, [
    ['class="menu-item" @click="() => openSettingsModal()"', `class="menu-item" role="button" tabindex="0"
          :aria-label="t('navigation.sidebar.status.settings')"
          @click="() => openSettingsModal()"
          @keydown.enter.prevent="!$event.repeat && openSettingsModal()"
          @keydown.space.prevent="!$event.repeat && openSettingsModal()"`]
  ])
  transforms.set(`${mainWindow}/App.vue`, [
    ['<style scoped>', `<style>
* {
  -webkit-app-region: initial !important;
  app-region: initial !important;
}
${readFileSync(new URL('./desktop-ui.css', import.meta.url), 'utf8')}
</style>

<style scoped>`]
  ])
  for (const [relative, anchor, gesture, label, scriptLang = 'ts'] of DRAG_REGIONS) {
    const file = join(sourceRoot, 'src/renderer', relative).replaceAll('\\', '/')
    const script = `<script setup lang="${scriptLang}">`
    const dragHandler = label === 'main'
      ? `(event: MouseEvent) => event.detail === 2
  ? nativeWindowIpc.call('window-manager-main/main-window', 'toggleMaximize')
  : nativeWindowIpc.call('window-manager-main/main-window', 'startDragging')`
      : `() => nativeWindowIpc.call('window-manager-main/${label}-window', 'startDragging')`
    transforms.set(file, [
      [anchor, `${anchor} ${gesture}="startNativeDrag"`],
      [
        script,
        `${script}
import { useInstance as useNativeShard } from '@renderer-shared/shards'
import { AkariIpcRenderer as NativeIpc } from '@renderer-shared/shards/ipc'

const nativeWindowIpc = useNativeShard(NativeIpc)
const startNativeDrag = ${dragHandler}`
      ]
    ])
  }

  return {
    name: 'mgs-league-native-renderer',
    enforce: 'pre',
    resolveId(id) {
      if (id === 'virtual:hkslgt-game-art-fallback') return fileURLToPath(new URL('./game-art-fallback.mjs', import.meta.url))
      if (id === IPC_MODULE) return IPC_SOURCE
      if (id === GAME_SHORTCUT_MODULE) return gameShortcut
      if (id === NOTICES_MODULE) return titlebar + 'NativeNotices.vue'
      if (id === MINI_ACTIVITY_MODULE) return miniActivity
      if (id === MINI_CHAMPION_REFERENCE_MODULE) return miniChampionReference
    },
    load(id) {
      if (id === gameShortcut) return readFileSync(GAME_SHORTCUT_COMPONENT, 'utf8')
      if (id === titlebar + 'NativeNotices.vue') return readFileSync(new URL('./NativeNotices.vue', import.meta.url), 'utf8')
      if (id === miniActivity) return readFileSync(MINI_ACTIVITY, 'utf8')
      if (id === miniChampionReference) return readFileSync(new URL('./MiniChampionReference.vue', import.meta.url), 'utf8')
      const file = id.split('?', 1)[0].replaceAll('\\', '/')
      if (file.startsWith(stagedSourcePrefix)) return artworkModule(file.slice(stagedSourcePrefix.length))
    },
    transform(source, id) {
      const normalized = id.replaceAll('\\', '/')
      if (normalized === updateButton) {
        return { code: readFileSync(UPDATE_BUTTON_COMPONENT, 'utf8'), map: null }
      }
      if (normalized.startsWith(stagedSourcePrefix)) {
        const logo = logoComponents.get(normalized.slice(stagedSourcePrefix.length))
        if (logo) return { code: `<template>${logo}</template>`, map: null }
      }
      if (normalized === opggView) {
        if (!source.includes('const { currentTab } = useOpgg()')) {
          throw new Error(`Unexpected OP.GG view in ${id}`)
        }
        return { code: readFileSync(OPGG_COMPANION, 'utf8'), map: null }
      }
      const patches = transforms.get(normalized)
      let code = normalized.startsWith(`${stagedSourcePrefix}src/`) ? useMitIconImports(source) : source
      if (normalized === titlebar + 'CommonButtons.vue') code = patchTitlebar(code, id)
      code = patchNativeMini(code, normalized, rendererRoot, replaceOnce)
      if (patches) {
        code = code.replaceAll('\r\n', '\n')
        for (const [anchor, replacement] of patches) {
          code = replaceOnce(code, anchor, replacement, id)
        }
        if (normalized === clientToolkit) {
          const nativeGate = 'as.nativeSupport.nativeInput.available'
          if (code.split(nativeGate).length !== 6) {
            throw new Error(`Unexpected native input gates in ${id}`)
          }
          code = code.replaceAll(nativeGate, 'gameHotkeyAvailable')
        }
      }
      if (code !== source) return { code, map: null }
    },
    transformIndexHtml(html, { filename }) {
      const opgg = filename.replaceAll('\\', '/') === opggHtml
      if (opgg) {
        html = replaceOnce(html, "default-src https: ws: 'self' data: blob: ;", "default-src 'self' data: blob:;", filename)
        html = replaceOnce(html, "connect-src https: ws: 'self';", "connect-src 'self';", filename)
      }
      const imageSources = opgg ? "data: blob: 'self'" : "https: akari: data: blob: 'self'"
      return replaceOnce(
        html,
        'connect-src ',
        `img-src ${imageSources} ${GAME_ART_ORIGIN}; connect-src ipc: http://ipc.localhost `,
        filename
      )
    }
  }
}

const DEVELOPMENT_PLUGINS = new Set([
  'vite-plugin-inspect',
  'vite-plugin-vue-inspector',
  'vite-plugin-vue-inspector:post',
  'vite-plugin-vue-devtools'
])

export function createNativeRendererConfig(renderer, sourceRoot, outDir) {
  const root = join(sourceRoot, 'src/renderer')
  const input = Object.fromEntries(
    Object.entries(WINDOW_ENTRIES).map(([label, filename]) => [label, join(root, filename)])
  )
  const { rollupOptions, rolldownOptions, ...buildOptions } = renderer.build ?? {}
  const plugins = (renderer.plugins ?? [])
    .flat(Infinity)
    .filter((plugin) => !DEVELOPMENT_PLUGINS.has(plugin?.name))

  return {
    ...renderer,
    configFile: false,
    root,
    base: './',
    plugins: [nativeRendererPlugin(sourceRoot), ...plugins],
    build: {
      ...buildOptions,
      outDir,
      emptyOutDir: false,
      rolldownOptions: { ...rollupOptions, ...rolldownOptions, input }
    }
  }
}

async function buildRenderer(args) {
  if (args.length !== 2) {
    throw new Error(
      'Usage: node build.mjs <staged League source directory> <frontendDist directory>'
    )
  }
  const sourceRoot = await realpath(args[0])
  const outDir = resolve(args[1])
  const outputFromSource = relative(sourceRoot, outDir)
  if (
    !isAbsolute(outputFromSource) &&
    outputFromSource !== '..' &&
    !outputFromSource.startsWith(`..${sep}`)
  ) {
    throw new Error(
      'The native renderer output directory must be outside the staged League source.'
    )
  }
  // The desktop bundle embeds this full directory. Reusing one with old hashed
  // chunks would retain obsolete assets in each new installation.
  const oldFiles = await readdir(outDir).catch((error) => {
    if (error.code === 'ENOENT') return []
    throw error
  })
  if (oldFiles.length) {
    throw new Error('The native renderer output must be a new or empty directory.')
  }

  process.chdir(sourceRoot)
  process.env.NODE_ENV = 'production'
  const sourceRequire = createRequire(join(sourceRoot, 'package.json'))
  const vite = await import(pathToFileURL(sourceRequire.resolve('vite')).href)
  // The pinned config uses the CommonJS directory binding for HTML entry paths.
  // The runner can supply it without writing a bundled config into the dependency cache.
  const { module: loaded } = await vite.runnerImport(join(sourceRoot, 'electron.vite.config.ts'), {
    root: sourceRoot,
    define: { __dirname: JSON.stringify(sourceRoot) }
  })
  if (!loaded.default?.renderer) {
    throw new Error('The staged League source has no renderer configuration.')
  }

  await vite.build(createNativeRendererConfig(loaded.default.renderer, sourceRoot, outDir))
  await Promise.all(Object.values(WINDOW_ENTRIES).map((filename) => stat(join(outDir, filename))))
  await copyFile(TOOLBOX_ICON, join(outDir, 'league.ico'))
  await writeFile(join(outDir, 'resg-display.js'), resgDisplayProgram(), 'utf8')
  console.log(`Native League renderer built at ${outDir}`)
}

// Direct invocation may reach the entry file through a Windows junction.
if (import.meta.main) {
  await buildRenderer(process.argv.slice(2))
}
