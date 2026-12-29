import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { stripTypeScriptTypes } from 'node:module'
import { join, resolve } from 'node:path'
import test from 'node:test'

import { createNativeRendererConfig } from './build.mjs'
import { MINI_ACTIVITY_MODULE, patchNativeMini } from './mini-renderer.mjs'

const stagedSource = resolve('staged-league-fixture')
const outDir = resolve('native-webview-dist')

test('a missing local champion portrait can use its official color image without forwarding a client path', async () => {
  const { gameArtFallbacks } = await import('./game-art-fallback.mjs')
  const path = 'http://league-art.localhost/lol-game-data/assets/v1/champion-icons/136.png'
  const champions = { 136: { alias: 'AurelionSol' } }
  assert.deepEqual(gameArtFallbacks(path, champions), ['https://game.gtimg.cn/images/lol/act/img/champion/AurelionSol.png'])
  for (const invalid of [null, path + '?auth=example', path.replace('136.png', '-1.png'), path.replace('champion-icons', 'profile-icons'), path.replace('league-art.localhost', 'other.invalid')]) {
    assert.deepEqual(gameArtFallbacks(invalid, champions), [])
  }
  assert.deepEqual(gameArtFallbacks(path, {}), [])
  assert.deepEqual(gameArtFallbacks(path, {136: { alias: '../other' }}), [])
})

test('profile icons try original public art before the default profile icon', async () => {
  const { gameArtFallbacks } = await import('./game-art-fallback.mjs')
  const dir = 'http://league-art.localhost/lol-game-data/assets/v1/profile-icons/'
  assert.deepEqual(gameArtFallbacks(dir + '29.jpg', {}), [
    'https://game.gtimg.cn/images/lol/act/img/profileicon/29.png',
    'https://ddragon.leagueoflegends.com/cdn/16.23.1/img/profileicon/29.png',
    'https://game.gtimg.cn/images/lol/act/img/profileicon/0.png'
  ])
  assert.equal(gameArtFallbacks(dir + '0.jpg', {})[0], 'https://game.gtimg.cn/images/lol/act/img/profileicon/0.png')
  for (const invalid of ['029.jpg', '-1.jpg', '4294967296.jpg', '29.jpg?token=example', '29.jpg#a', '../29.jpg']) {
    assert.deepEqual(gameArtFallbacks(dir + invalid, {}), [])
  }
  assert.deepEqual(gameArtFallbacks(dir.replace('league-art.localhost', 'other.invalid') + '29.jpg', {}), [])
})

test('history icons can recover by ID after a persistent image error or a missing catalog entry', async () => {
  const { gameArtFallbacks } = await import('./game-art-fallback.mjs')
  const local = 'http://league-art.localhost/lol-game-data/assets/'
  const tencent = 'https://game.gtimg.cn/images/lol/act/img/'
  const item = local + 'ASSETS/Items/Icons2D/3006_Class_T2_BerserkersGreaves.png'
  for (const [source, kind, id, remote] of [
    [item, 'item', 3006, 'item/3006.png'],
    [null, 'item', 6672, 'item/6672.png'],
    [null, 'spell', 4, 'spell/SummonerFlash.png'],
    [local + 'DATA/Spells/Icons2D/Summoner_Mark.png', 'spell', 32, 'spell/SummonerSnowball.png'],
    [null, 'perk', 8005, 'rune/8005.png'],
    [null, 'perk-style', 8100, 'rune/7200_Domination.png']
  ]) {
    assert.equal(gameArtFallbacks(source, {}, kind, id)[0], tencent + remote)
  }
  assert.equal(gameArtFallbacks(null, {}, 'item', 6672)[1],
    'https://ddragon.leagueoflegends.com/cdn/16.23.1/img/item/6672.png')
  const rune = local + 'v1/perk-images/Styles/Precision/PressTheAttack/PressTheAttack.png'
  assert.equal(gameArtFallbacks(rune, {}, 'perk', 8005)[1],
    'https://ddragon.leagueoflegends.com/cdn/img/perk-images/Styles/Precision/PressTheAttack/PressTheAttack.png')
  for (const id of [0, -1, 4294967296, 2.5, '3006']) {
    assert.deepEqual(gameArtFallbacks(null, {}, 'item', id), [])
  }
  assert.deepEqual(gameArtFallbacks(null, {}, 'spell', 999), [])
})

test('the augment fallback only maps validated public filenames in known augmentation families', async () => {
  const { gameArtFallbacks } = await import('./game-art-fallback.mjs')
  const dir = 'http://league-art.localhost/lol-game-data/assets/'
  assert.deepEqual(gameArtFallbacks(dir + 'ASSETS/Maps/Particles/Kiwi/MagicMissile_small.png', {}), [
    'https://game.gtimg.cn/images/lol/act/img/rune/magicmissile_small.png'
  ])
  assert.deepEqual(gameArtFallbacks(dir + 'ASSETS/UX/Kiwi/Augments/Icons/FirstAidKit_small.png', {}), [
    'https://game.gtimg.cn/images/lol/act/img/rune/firstaidkit_small.png'
  ])
  for (const invalid of [
    'ASSETS/Maps/Particles/Kiwi/arbitrary_small.png',
    'ASSETS/UX/Kiwi/Augments/Icons/../MagicMissile_small.png',
    'ASSETS/UX/Kiwi/Augments/Icons/%2e%2e/MagicMissile_small.png',
    'ASSETS/UX/Kiwi/Augments/Icons/a%2fMagicMissile_small.png',
    'ASSETS/UX/Kiwi/Augments/Icons/MagicMissile_small.png?token=example',
    'ASSETS/UX/Kiwi/Augments/Icons/MagicMissile_small.png#fragment',
    'ASSETS/UX/Kiwi/Augments/Icons/MagicMissile_small.svg'
  ]) {
    assert.deepEqual(gameArtFallbacks(dir + invalid, {}), [])
  }
})

test('the native renderer substitutes local vector artwork for bundled brand and game images', () => {
  const plugin = createNativeRendererConfig({}, stagedSource, outDir).plugins[0]
  const shared = join(stagedSource, 'src/renderer-shared')
  const launchers = ['league', 'riotclient', 'wegame'].map((name) =>
    plugin.load?.(`${join(shared, 'assets/ico', `${name}.ico`)}?url`)
  )
  for (const launcher of launchers) {
    assert.match(launcher ?? '', /^export default "data:image\/svg\+xml,/)
  }
  assert.equal(new Set(launchers).size, 3)

  const oldArtwork = [
    'assets/logo/maxgamestudio-logo.png',
    'assets/ranked-icons/bronze.png',
    'assets/ranked-icons-large/challenger.png',
    'assets/champions/bravery-circle.png',
    'components/match-card/map-images/12.png'
  ]
  for (const original of oldArtwork) {
    assert.match(plugin.load?.(join(shared, original)) ?? '', /^export default "data:image\/svg\+xml,/)
  }
  assert.equal(plugin.load?.(join(shared, 'assets/champions/unrelated.png')), undefined)

  const originalLogo = '<template><svg><path id="original-brand" /></svg></template>'
  for (const logo of ['AkariLogo', 'OpggIcon']) {
    const component = `${join(shared, 'assets/icon', logo)}.vue`
    const result = plugin.transform(originalLogo, component)?.code ?? originalLogo
    assert.match(result, /<svg/)
    assert.doesNotMatch(result, /original-brand|assets\/logo\/|data:image\/png/)
  }
})

test('About preserves icon bindings and shows the license distributed with HKsLGT', () => {
  const plugin = createNativeRendererConfig({}, stagedSource, outDir).plugins[0]
  const about = join(stagedSource, 'src/renderer/src-main-window/components/settings-modal/AboutPane.vue')
  const original = "import { Github as GithubIcon, Star as StarIcon } from '@vicons/fa'\n" +
    `<NStatistic :label="t('settings.about.stats.license')" value="MIT" />`
  const result = plugin.transform(original, about)?.code ?? original
  const license = readFileSync(new URL('../../../../LICENSE', import.meta.url), 'utf8')
  assert.match(license, /^SPDX-License-Identifier: LicenseRef-MITNC-1\.0$/m)
  assert.equal(result, "import { CodeSlashOutline as GithubIcon, StarOutline as StarIcon } from '@vicons/ionicons5'\n" +
    `<NStatistic :label="t('settings.about.stats.license')" value="MITNC-1.0" />`)
})

test('selects the three bundled windows and allows local Tauri IPC and game art in their CSP', () => {
  const vue = { name: 'vite:vue' }
  const devtools = { name: 'vite-plugin-vue-devtools' }
  const config = createNativeRendererConfig({ plugins: [vue, [devtools]] }, stagedSource, outDir)

  assert.equal(config.root, join(stagedSource, 'src/renderer'))
  assert.equal(config.base, './')
  assert.deepEqual(config.build.rolldownOptions.input, {
    main: join(config.root, 'main-window.html'),
    aux: join(config.root, 'aux-window.html'),
    opgg: join(config.root, 'opgg-window.html')
  })
  assert.equal(config.build.outDir, outDir)
  assert.equal(config.build.emptyOutDir, false)
  assert.equal(config.plugins.includes(vue), true)
  assert.equal(config.plugins.includes(devtools), false)

  const html =
    '<meta http-equiv="Content-Security-Policy" content="script-src \'self\'; connect-src \'self\';">'
  assert.equal(
    config.plugins[0].transformIndexHtml(html, {
      filename: config.build.rolldownOptions.input.main
    }),
    html.replace("connect-src 'self'", "img-src https: akari: data: blob: 'self' http://league-art.localhost; connect-src ipc: http://ipc.localhost 'self'")
  )
})

test('native OP.GG keeps the local shell and opens the official guide only through an explicit action', () => {
  const config = createNativeRendererConfig({}, stagedSource, outDir)
  const plugin = config.plugins[0]
  const opgg = join(config.root, 'src-opgg-window')
  const app = "import { provideOpgg } from './opgg/context'\n\nprovideOpgg()\n"
  const shards = "import { OpggRenderer } from './opgg'\nmanager.use(OpggRenderer)\nmanager.use(AkariIpcRenderer)\n"
  assert.doesNotMatch(plugin.transform(app, join(opgg, 'App.vue')).code, /provideOpgg/)
  assert.equal(plugin.transform(shards, join(opgg, 'shards/index.ts')).code, 'manager.use(AkariIpcRenderer)\n')
  const view = plugin.transform('const { currentTab } = useOpgg()', join(opgg, 'opgg/OpggView.vue')).code
  assert.match(view, /@click="openGuide"/)
  assert.match(view, /ipc\.call\(namespace, 'openGuide'\)/)
  assert.doesNotMatch(view, /https?:|\bfetch\b|axios|provideOpgg/)
  const meta = "default-src https: ws: 'self' data: blob: ; connect-src https: ws: 'self';"
  const html = plugin.transformIndexHtml(meta, { filename: config.build.rolldownOptions.input.opgg })
  assert.match(html, /default-src 'self' data: blob:;/)
  assert.match(html, /connect-src ipc: http:\/\/ipc\.localhost 'self';/)
  assert.doesNotMatch(html, /https:|ws:/)
})

test('the native automation page keeps every upstream gameflow control and orders queue strategies', () => {
  const config = createNativeRendererConfig({}, stagedSource, outDir)
  const file = join(config.root, 'src-main-window/views/automation/AutoGameflow.vue')
  const supported = [
    'AutoAcceptEnabled', 'AutoAcceptDelaySeconds', 'AutoHonorEnabled', 'PlayAgainEnabled',
    'AutoMatchmakingEnabled', 'AutoMatchmakingMinimumMembers', 'AutoMatchmakingDelaySeconds',
    'AutoMatchmakingWaitForInvitees', 'AutoMatchmakingRematchStrategy',
    'AutoMatchmakingRematchFixedDuration', 'AutoReconnectEnabled', 'AutoSkipLeaderEnabled',
    'AutoHandleInvitationsEnabled', 'RejectInvitationWhenAway', 'InvitationHandlingStrategies',
    'AutoSendARAMTeamSideEnabled', 'AutoSendARAMTeamSideVisibleToTeam'
  ]
  const liveRows = supported.map((name) => `<NSwitch @update:value="(v) => shard.set${name}(v)" />`).join('\n')
  const source = `<template>
${liveRows}
          <SettingsRow
            :label-width="260"
            align="start"
          >
              <NPopselect
                :options="queueTypeOptions"
              />
          </SettingsRow>
</template>
<script setup lang="ts">
import { computed } from 'vue'
const invitationStrategiesPopselectArray = computed(() => {
  return Object.keys(store.settings.invitationHandlingStrategies)
})

const handleChangeInvitationStrategies = (value: string[]) => {
  const newStrategies: Record<string, string> = {}

  for (const strategy of value) {
    if (store.settings.invitationHandlingStrategies[strategy]) {
      newStrategies[strategy] = store.settings.invitationHandlingStrategies[strategy]
    } else {
      newStrategies[strategy] = 'ignore'
    }
  }

  shard.setInvitationHandlingStrategies(newStrategies)
}

const { t } = useTranslation()

const queueTypes = computed(() => {
  return {
    '<DEFAULT>': {
      label: t('automation.gameflow.invitationHandlingStrategies.queueTypes.default'),
      order: 0
    },
    RANKED_SOLO_5x5: {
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
    ARAM_UNRANKED_5x5: {
      label: t('queueTypes.ARAM_UNRANKED_5x5', { ns: 'common' }),
      order: 300
    },
    KIWI: {
      label: t('queueTypes.KIWI', { ns: 'common' }),
      order: 310
    },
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
    }
  }
})

const invitationStrategiesArray = computed(() => {
  return Object.entries(store.settings.invitationHandlingStrategies)
    .map(([queueType, strategy]) => {
      return {
        queueType,
        strategy
      }
    })
    .toSorted((a, b) => {
      const aQueueTypeOrder = queueTypes[a.queueType] ? queueTypes[a.queueType].order : 0
      const bQueueTypeOrder = queueTypes[b.queueType] ? queueTypes[b.queueType].order : 0

      return aQueueTypeOrder - bQueueTypeOrder
    })
})

const queueTypeOptions = computed(() => {
  return Object.keys(queueTypes.value)
    .map((key) => {
      return {
        value: key,
        label: queueTypes.value[key].label
      }
    })
    .toSorted((a, b) => {
      return queueTypes.value[a.value].order - queueTypes.value[b.value].order
    })
})

const handleChangeInvitationStrategy = (queueType: string, strategy: string) => {
  const newObj = { ...store.settings.invitationHandlingStrategies }
  newObj[queueType] = strategy
  shard.setInvitationHandlingStrategies(newObj)
}
</script>`
  const native = config.plugins[0].transform(source, file).code
  assert.ok(native.includes(liveRows))
  assert.match(native, /control-full-line/)
  assert.match(native, /:options="queueTypeOptions"/)
  assert.match(native, /v-model:show="showQueuePicker"/)
  const script = native.match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1].replace(/^import .*$/gm, '')
    .replace('const { t } = useTranslation()', '')
  const store = { settings: { invitationHandlingStrategies: {
    KIWI: 'accept', NORMAL: 'decline', ARAM_UNRANKED_5x5: 'ignore', '<DEFAULT>': 'accept', OTHER: 'ignore'
  } } }
  let deactivate
  const create = new Function('t', 'store', 'shard', 'computed', 'ref', 'onDeactivated',
    stripTypeScriptTypes(script) + '\nreturn { showQueuePicker, invitationStrategiesArray, invitationStrategiesPopselectArray, queueTypeOptions, handleChangeInvitationStrategies, handleChangeInvitationStrategy }')
  const ui = create(key => key, store,
    { setInvitationHandlingStrategies: strategies => { store.settings.invitationHandlingStrategies = strategies } },
    getter => ({ get value() { return getter() } }), value => ({ value }), fn => { deactivate = fn })
  const queueKeys = ['<DEFAULT>', 'ARAM_UNRANKED_5x5', 'KIWI']
  assert.deepEqual(ui.queueTypeOptions.value.map(s => s.value), queueKeys)
  assert.deepEqual(ui.invitationStrategiesArray.value.map(s => s.queueType), queueKeys)
  assert.deepEqual([...ui.invitationStrategiesPopselectArray.value].sort(), [...queueKeys].sort())
  ui.handleChangeInvitationStrategies(['KIWI', '<DEFAULT>', 'NORMAL', 'bad'])
  assert.deepEqual(store.settings.invitationHandlingStrategies, {
    NORMAL: 'decline', OTHER: 'ignore', KIWI: 'accept', '<DEFAULT>': 'accept'
  })
  ui.handleChangeInvitationStrategy('KIWI', 'decline')
  assert.equal(store.settings.invitationHandlingStrategies.NORMAL, 'decline')
  assert.equal(store.settings.invitationHandlingStrategies.KIWI, 'decline')
  ui.showQueuePicker.value = true
  deactivate()
  assert.equal(ui.showQueuePicker.value, false)
})

test('away handling labels accurately describe paused automation in both locales', () => {
  const plugin = createNativeRendererConfig({}, stagedSource, outDir).plugins[0]
  const english = plugin.transform(`      label: Reject When Away
      description: Automatically rejects lobby invitations when the game status is set to Away.`,
    join(stagedSource,'src/shared/i18n/en/renderer/automation.yaml')).code
  assert.match(english, /Pause When Away/)
  assert.match(english, /Pauses automatic handling/)
  const chinese = plugin.transform(`      label: 离开时拒绝邀请
      description: 当游戏状态为离开时，将拒绝所有房间邀请`,
    join(stagedSource,'src/shared/i18n/zh-CN/renderer/automation.yaml')).code
  assert.match(chinese, /离开时暂停处理邀请/)
  assert.match(chinese, /暂停自动处理房间邀请/)
})

test('the miscellaneous automation tab uses native friend state and keeps upstream replies and scheduling', async () => {
  const config = createNativeRendererConfig({}, stagedSource, outDir)
  const file = join(config.root, 'src-main-window/views/automation/AutoMisc.vue')
  const source = `<template>
    <NSwitch @update:value="(v) => am.setAutoReplyEnabled(v)" />
    <NCheckbox @update:checked="(v) => am.setAutoReplyEnableOnAway(v)" />
    <NButton @click="handleSaveText" />
    <NButton :disabled="!lcs.isConnected" @click="toggleInvitation(friend.puuid)" />
</template>
<script setup lang="ts">
import { useSelfHostedLcuDataStore } from '@main-window/shards/self-hosted-lcu-data/store'
import { computed, ref, watchEffect } from 'vue'
const shs = useSelfHostedLcuDataStore()
const sortedFriends = computed(() => {
  return shs.friends.toSorted((a, b) => {
    return 0
  })
})
const isInLobby = computed(() => {
  return lcs.lobby.lobby !== null
})
const isScheduled = (puuid: string) => ags.friendsToBeInvited.includes(puuid)
const handleSaveText = async () => { await am.setAutoReplyText(tempText.value) }
const toggleInvitation = async (puuid: string) => {
  const currentList = [...ags.friendsToBeInvited]
  if (isScheduled(puuid)) {
    const newList = currentList.filter((p) => p !== puuid)
    await ag.setFriendsToBeInvited(newList)
  } else {
    const newList = [...currentList, puuid]
    await ag.setFriendsToBeInvited(newList)
  }
}
</script>`
  const native = config.plugins[0].transform(source, file).code
  for (const setter of ['setAutoReplyText', 'setAutoReplyEnabled', 'setAutoReplyEnableOnAway', 'setFriendsToBeInvited']) {
    assert.ok(native.includes(setter))
  }
  assert.doesNotMatch(native, /useSelfHostedLcuDataStore|shs\.friends|lcs\.lobby\.lobby/)
  const script = native.match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1].replace(/^import .*$/gm, '')
  const create = new Function(
    'useInstance', 'AkariIpcRenderer', 'ref', 'computed', 'onActivated', 'onDeactivated', 'message',
    'ags', 'ag', 'lcs', 't', stripTypeScriptTypes(script) + '\nreturn { sortedFriends, toggleInvitation }'
  )
  const calls = []
  const ags = { canScheduleInvites: true, friends: [{ puuid: 'fixture' }], friendsToBeInvited: [] }
  let activate
  let deactivate
  let finish
  const ui = create(
    () => ({ call: async (...args) => calls.push(args) }), Symbol('ipc'),
    value => ({ value }), getter => ({ get value() { return getter() } }),
    fn => { activate = fn }, fn => { deactivate = fn }, { error: () => {} },
    ags, { setFriendsToBeInvited: async (list) => {
      calls.push(list)
      await new Promise(resolve => { finish = resolve })
      ags.friendsToBeInvited = list
    } }, { isConnected: true }, key => key
  )
  assert.deepEqual(ui.sortedFriends.value, [])
  activate()
  await new Promise(resolve => setImmediate(resolve))
  assert.deepEqual(ui.sortedFriends.value, ags.friends)
  assert.deepEqual(calls, [['auto-gameflow-main', 'watchFriends', true]])
  const invite = ui.toggleInvitation('fixture')
  await ui.toggleInvitation('fixture')
  assert.deepEqual(calls[1], ['fixture'])
  assert.equal(calls.length, 2)
  finish()
  await invite
  const cancel = ui.toggleInvitation('fixture')
  assert.deepEqual(calls[2], [])
  finish()
  await cancel
  deactivate()
  await new Promise(resolve => setImmediate(resolve))
  assert.deepEqual(ui.sortedFriends.value, [])
  assert.deepEqual(calls[3], ['auto-gameflow-main', 'watchFriends', false])

  const store = join(stagedSource, 'src/renderer-shared/shards/auto-gameflow/store.ts')
  const convertedStore = config.plugins[0].transform(
    '  const friendsToBeInvited = shallowRef<string[]>([])\n  return {\n    friendsToBeInvited\n  }', store
  ).code
  assert.match(convertedStore, /const canScheduleInvites = ref\(false\)/)
  assert.match(convertedStore, /friendsToBeInvited,\n    canScheduleInvites,\n    friends/)
  const selfHosted = join(config.root, 'src-main-window/shards/self-hosted-lcu-data/index.ts')
  const converted = config.plugins[0].transform(`import { watchFriendsUpdate } from './friends-watcher'
    this._setupInAppScope.addSetupFn(() => watchFriendsUpdate())
    this._setupInAppScope.addSetupFn(() => watchQueuesUpdate())
`, selfHosted).code
  assert.doesNotMatch(converted, /watchFriendsUpdate/)
  assert.match(converted, /watchQueuesUpdate/)
})

test('Mini queue time reports actual elapsed, estimate, penalty and configured rematch cap', () => {
  const adapter = readFileSync(new URL('./mini-renderer.mjs', import.meta.url), 'utf8')
  const formatSource = adapter.match(/const formatMatchmakingSearchText = [\s\S]*?\n}/)?.[0]
  assert.ok(formatSource)
  const elapsed = { value: 5.2 }
  const wait = { value: 0 }
  const penalty = { value: 0 }
  const agfs = { settings: { autoMatchmakingEnabled: false, autoMatchmakingRematchStrategy: 'never', autoMatchmakingRematchFixedDuration: 2 } }
  const format = new Function('elapsedQueueSeconds', 'penaltyTime', 'penaltyTotalTime', 'agfs', 't',
    `${stripTypeScriptTypes(formatSource)}\nreturn formatMatchmakingSearchText`
  )(elapsed, wait, penalty, agfs, (key) => key.endsWith('atMost') ? 'At most' : 'Wait')
  assert.equal(format({ timeInQueue: 5, estimatedQueueTime: 20 }), '5.2 s / 20.0 s')
  assert.equal(format({ timeInQueue: 5 }), '5.2 s')
  elapsed.value = null
  assert.equal(format({ timeInQueue: 4 }), '4.0 s')
  wait.value = 2
  penalty.value = 5
  assert.equal(format({ timeInQueue: 4 }), 'Wait 2 s (5 s)')
  agfs.settings.autoMatchmakingEnabled = true
  agfs.settings.autoMatchmakingRematchStrategy = 'fixed-duration'
  assert.equal(format({ timeInQueue: 4 }), 'Wait 2 s (5 s)')
  wait.value = 0
  penalty.value = 0
  assert.equal(format({ timeInQueue: 1, estimatedQueueTime: 20 }), '1.0 s (At most 2 s) / 20.0 s')
  agfs.settings.autoMatchmakingRematchStrategy = 'estimated-duration'
  assert.equal(format({ timeInQueue: 1, estimatedQueueTime: 20 }), '1.0 s / 20.0 s')
})

test('the native Mini keeps the original lounge and champion-selection components', () => {
  const config = createNativeRendererConfig({}, stagedSource, outDir)
  const indicator = join(config.root, 'src-aux-window/views/Indicator.vue')
  const source = `<template>
  <KeepAlive>
    <ChampSelect v-if="currentPage === 'champ-select'" />
    <Lounge v-else-if="currentPage === 'lounge'" />
    <Placeholder v-else />
  </KeepAlive>
</template>

<script setup lang="ts">
import { useLeagueClientStore } from '@renderer-shared/shards/league-client/store'
import { computed } from 'vue'

import ChampSelect from './ChampSelect.vue'
import Lounge from './Lounge.vue'
import Placeholder from './Placeholder.vue'

const lcs = useLeagueClientStore()

const currentPage = computed(() => {
  switch (lcs.gameflow.phase) {
    case 'Lobby':
      return 'lounge'
  }
  return 'placeholder'
})
</script>`
  const native = config.plugins[0].transform(source, indicator)?.code ?? source
  assert.match(native, /<ChampSelect v-if="currentPage === 'champ-select'"/)
  assert.match(native, /<Lounge v-else-if="currentPage === 'lounge'"/)
  assert.match(native, /<Placeholder v-else\s*\/>/)
  assert.match(native, /provideNativeAuxActivity/)
  assert.doesNotMatch(native, /aux-draft-confirming|verifyingDraft|syncError|Champion bench/)
})

test('the Mini adapter leaves the stock bench and champion-selection layout free of added countdowns or notices', () => {
  const adapter = readFileSync(new URL('./mini-renderer.mjs', import.meta.url), 'utf8')
  const renderer = createNativeRendererConfig({}, stagedSource, outDir).plugins[0]
  const activity = renderer.load(renderer.resolveId(MINI_ACTIVITY_MODULE))
  assert.doesNotMatch(adapter, /aux-draft-timer|remainingSeconds/)
  assert.doesNotMatch(adapter, /aux-draft-waiting/)
  assert.doesNotMatch(activity, /remainingSeconds|verifyingDraft/)
})

test('Mini shows the selected allies and local spells in a read-only team strip', () => {
  const config = createNativeRendererConfig({}, stagedSource, outDir)
  const filename = join(config.root, 'src-aux-window/views/ChampSelect.vue')
  const original = `<template>
  <NScrollbar class="box-border px-3 py-2">
    <BenchChampionsMini style="margin-bottom: 4px" />
    <ChampSelectActions style="margin-bottom: 4px" />
    <AutomationPlan style="margin-bottom: 4px" />
    <SkinSelectionMini style="margin-bottom: 4px" />
    <ChampSelectOperations />
  </NScrollbar>
</template>
<script setup lang="ts">
import { NScrollbar } from 'naive-ui'
</script>`
  const native = config.plugins[0].transform(original, filename)?.code ?? original
  assert.ok(native.indexOf('<ChampSelectOperations') < native.indexOf('<ChampSelectActions'))
  assert.equal(native.match(/<ChampSelectOperations\b/g)?.length, 1)
  const team = native.match(/<section\b[\s\S]*?<\/section>/)?.[0]
  assert.ok(team, 'the actual ChampSelect transform must render the team section')
  assert.match(team, /v-if="view\?\.team\?\.length"/)
  assert.match(team, /v-for="member in view.team"/)
  assert.match(team, /:data-local="member.isLocal"/)
  assert.match(team, /<ChampionIcon[\s\S]*?:champion-id="member.championId"/)
  assert.match(team, /v-else[^>]+class="mini-team-champion-empty/)
  assert.match(team, /v-for="\(spell, slot\) in member.spells"/)
  assert.match(team, /<SummonerSpellDisplay[\s\S]*?:spell-id="spell"[\s\S]*?:alt="resources.summonerSpells.name\(spell\)"/)
  assert.doesNotMatch(team, /@click|@keydown|role="button"|type="button"|tabindex/)
  for (const required of ['BenchChampionsMini','ChampSelectActions','AutomationPlan','SkinSelectionMini','ChampSelectOperations']) {
    assert.ok(native.includes(original.match(new RegExp('<' + required + '[^>]*>'))[0]))
  }
})

test('Mini bench controls respect current champion and reroll capability', async () => {
  // Exercise the relevant pinned component fragments without requiring an upstream checkout.
  const original = `<template>
  <NButton
            :disabled="rerollsRemaining === 0 || isRerolling"
            size="tiny" />
  <NButton
            :disabled="rerollsRemaining === 0 || isRerolling"
            @click="() => handleReroll(true)" />
  <ChampionIcon
              class="size-8 cursor-pointer rounded-sm border border-black/10 dark:border-white/10"
              :class="[{
                  'cursor-not-allowed grayscale-[0.8]':
                    !isChampionSwappable(c.championId) || !canUseBench
              }]"
              :champion-id="c.championId"
              @click="() => handleBenchSwapOrPick(c.championId)"
              @click.right="handleBenchSwapOrPick(c.championId, false)" />
</template>
<script setup lang="ts">
const combinedChampions = computed(() => {
  if (!lcs.champSelect.session?.benchEnabled) {
    return null
  }

  const originalBenchChampions = lcs.champSelect.session.benchChampions || []
  return originalBenchChampions
})
const isChampionSwappable = (championId: number) => {
  if (!championId || !lcs.champSelect.session) {
    return false
  }
  return lcs.champSelect.currentPickableChampionIds.has(championId)
}
const isRerolling = ref(false)
const isSwappingOrPicking = ref(false)
const handleBenchSwapOrPick = async (championId: number) => {
  if (!isChampionSwappable(championId)) {
    return
  }
  await run('swapBenchChampion', championId)
}
const handleReroll = async (grabBack = false) => {
  if (isRerolling.value) {
    return
  }
  await run(grabBack ? 'charityReroll' : 'reroll')
}
</script>`
  const rendererRoot = join(stagedSource, 'src/renderer')
  const filename = join(rendererRoot, 'src-aux-window/components/BenchChampionsMini.vue').replaceAll('\\', '/')
  const native = patchNativeMini(original, filename, rendererRoot, (code, anchor, replacement) => code.replace(anchor, replacement))
  assert.doesNotMatch(native, /class="size-8 cursor-pointer/)
  assert.match(native, /'cursor-pointer': canChooseCard\(c\.championId\)/)
  assert.match(native, /'cursor-not-allowed': !canChooseCard\(c\.championId\)/)
  assert.match(native, /:aria-disabled="!canChooseCard\(c\.championId\)"/)
  assert.match(native, /:tabindex="canChooseCard\(c\.championId\) \? 0 : -1"/)
  assert.match(native, /@contextmenu\.prevent="handleBenchSwapOrPick\(c\.championId, false\)"/)
  assert.equal([...native.matchAll(/:disabled="rerollBlocked"/g)].length, 2)

  const script = stripTypeScriptTypes(native.match(/<script setup lang="ts">([\s\S]*?)<\/script>/)[1], { mode: 'transform' })
  const create = new Function('lcs', 'pending', 'selectionBlocked', 'cardBlocked', 'canUseBench', 'rerollsRemaining', 'run', 'ref', 'computed',
    `${script}\nreturn { combinedChampions, canChooseCard, rerollBlocked, handleBenchSwapOrPick, handleReroll }`)
  const lcs = { champSelect: {
    currentChampion: 22,
    currentPickableChampionIds: new Set([22, 103]),
    session: { benchEnabled: true, benchChampions: [{ championId: 22 }, { championId: 103 }], allowRerolling: false }
  } }
  const pending = { value: false }
  const remaining = { value: 2 }
  const calls = []
  const bench = create(lcs, pending, { value: false }, { value: false }, { value: true }, remaining,
    async (...args) => { calls.push(args) }, (value) => ({ value }), (getter) => ({ get value() { return getter() } }))
  assert.deepEqual(bench.combinedChampions.value, [{ championId: 103 }])
  lcs.champSelect.session.benchEnabled = false
  assert.deepEqual(bench.combinedChampions.value, [{ championId: 103 }])
  assert.equal(bench.canChooseCard(103), false)
  await bench.handleBenchSwapOrPick(103)
  assert.deepEqual(calls, [])
  lcs.champSelect.session.benchEnabled = true
  assert.equal(bench.canChooseCard(22), false)
  assert.equal(bench.canChooseCard(103), true)
  await bench.handleBenchSwapOrPick(22)
  await bench.handleBenchSwapOrPick(103)
  assert.deepEqual(calls.splice(0), [['swapBenchChampion', 103]])
  assert.equal(bench.rerollBlocked.value, true)
  await bench.handleReroll()
  await bench.handleReroll(true)
  assert.deepEqual(calls, [])

  lcs.champSelect.session.allowRerolling = true
  assert.equal(bench.rerollBlocked.value, false)
  await bench.handleReroll()
  await bench.handleReroll(true)
  assert.deepEqual(calls.splice(0), [['reroll'], ['charityReroll']])
  pending.value = true
  assert.equal(bench.canChooseCard(103), false)
  await bench.handleBenchSwapOrPick(103)
  await bench.handleReroll()
  assert.deepEqual(calls, [])
  assert.equal(bench.rerollBlocked.value, true)
  pending.value = false
  remaining.value = 0
  assert.equal(bench.rerollBlocked.value, true)
})

test('Mini actions wait for current activity, send scoped payloads once and surface rejections', async () => {
  const renderer = createNativeRendererConfig({}, stagedSource, outDir).plugins[0]
  const modulePath = renderer.resolveId(MINI_ACTIVITY_MODULE)
  const source = renderer.load(modulePath).replace(/^import .*$/gm, '').replace(/^export /gm, '')
  const script = stripTypeScriptTypes(source, { mode: 'transform' })
  let mounted
  let resolveCall
  let fail = false
  const calls = []
  const warnings = []
  const IPC = Symbol('IPC')
  const sync = {
    async sync(namespace, name, state) {
      assert.equal(namespace, 'aux-activity-main')
      assert.equal(name, 'state')
      state.view = { phase: 'ChampSelect', selectionActionable: false }
    }
  }
  const ipc = {
    call(...args) {
      calls.push(args)
      if (fail) return Promise.reject({ message: 'The selected champion is no longer available.' })
      return new Promise((resolve) => { resolveCall = resolve })
    }
  }
  const createActivity = new Function(
    'useInstance', 'AkariIpcRenderer', 'PiniaMobxUtilsRenderer', 'useAppCommonStore', 'useMessage',
    'shallowReactive', 'computed', 'ref', 'onMounted', 'provide', `${script}\nreturn provideNativeAuxActivity()`
  )
  const activity = createActivity(
    (type) => type === IPC ? ipc : sync, IPC, Symbol('sync'),
    () => ({ settings: { locale: 'en' } }), () => ({ warning: (message) => warnings.push(message) }),
    (object) => object, (getter) => ({ get value() { return getter() } }), (value) => ({ value }),
    (callback) => { mounted = callback }, () => {}
  )
  assert.equal(await activity.run('leaveGame'), false)
  await mounted()
  assert.equal(activity.selectionBlocked.value, true)
  for (const action of [
    ['swapBenchChampion', 103], ['leaveGame'], ['chooseChampion', 22, false],
    ['selectSkin', 22001], ['pauseAutoSelect', true], ['charityReroll'], ['reroll']
  ]) {
    assert.equal(await activity.run(...action), false)
  }
  assert.deepEqual(calls, [])
  activity.view.value.firstPickActionId = 0
  assert.equal(activity.selectionBlocked.value, true)
  assert.equal(await activity.run('leaveGame'), false)
  const pick = activity.run('chooseChampion', 22, false)
  assert.equal(activity.pending.value, true)
  assert.equal(await activity.run('swapBenchChampion', 103), false)
  resolveCall(null)
  assert.equal(await pick, true)
  assert.equal(activity.pending.value, false)
  activity.view.value.firstPickActionId = null
  activity.view.value.benchSwapActionable = true
  assert.equal(activity.selectionBlocked.value, true)
  for (const action of [['leaveGame'], ['chooseChampion', 22, true], ['selectSkin', 22001], ['reroll']]) {
    assert.equal(await activity.run(...action), false)
  }
  const swap = activity.run('swapBenchChampion', 103)
  assert.equal(activity.pending.value, true)
  assert.equal(await activity.run('swapBenchChampion', 103), false)
  resolveCall(null)
  assert.equal(await swap, true)
  activity.view.value.benchSwapActionable = false
  assert.equal(await activity.run('swapBenchChampion', 103), false)
  activity.view.value.selectionActionable = true
  assert.equal(await activity.run('chooseChampion', 22, true), false)
  fail = true
  assert.equal(await activity.run('selectSkin', 22001), false)
  fail = false
  const charity = activity.run('charityReroll')
  resolveCall({ rerolled: true, grabbedBack: false, swapReason: 'The bench changed.' })
  assert.equal(await charity, true)
  assert.deepEqual(calls, [
    ['aux-activity-main', 'chooseChampion', 22, false],
    ['aux-activity-main', 'swapBenchChampion', 103],
    ['aux-activity-main', 'selectSkin', 22001],
    ['aux-activity-main', 'charityReroll']
  ])
  assert.deepEqual(warnings, [
    'The selected champion is no longer available.',
    'Rerolled. The original champion was not recovered. The bench changed.'
  ])
})

test('Mini tries the local Riot queue badge before its fixed public copy in ARAM and Mayhem only', () => {
  const renderer = createNativeRendererConfig({}, stagedSource, outDir).plugins[0]
  const source = renderer.load(renderer.resolveId(MINI_ACTIVITY_MODULE)).replace(/^import .*$/gm, '').replace(/^export /gm, '')
  const script = stripTypeScriptTypes(source, { mode: 'transform' })
  const create = new Function(
    'useGameResourceProvider', 'ref', 'computed', 'watch', 'view', `${script}\nreturn useNativeModeIcon(view)`
  )
  const badge = '/lol-game-data/assets/content/src/LeagueClient/GameModeAssets/ARAM/img/game-select-icon-hover.png'
  const proxy = 'http://league-art.localhost'
  const publicBadge = 'https://raw.communitydragon.org/16.19/plugins/rcp-be-lol-game-data/global/default/content/src/leagueclient/gamemodeassets/aram/img/game-select-icon-hover.png'
  const view = { value: null }
  let handlers
  const icon = create(
    () => ({ assets: { resolve: (path) => proxy + path } }),
    (value) => ({ value }),
    (getter) => ({ get value() { return getter() } }),
    (sources, callback) => { handlers = { sources, callback } },
    view
  )
  function show(gameMode, modeIconPath) {
    const before = handlers.sources.map((source) => typeof source === 'function' ? source() : source.value)
    view.value = { gameMode, modeIconPath }
    const after = handlers.sources.map((source) => typeof source === 'function' ? source() : source.value)
    if (before.some((value, index) => value !== after[index])) handlers.callback()
  }
  const fail = (currentSrc) => icon.handleModeIconError({ currentTarget: { currentSrc } })
  assert.equal(icon.modeIconSrc.value, null)
  show('ARAM', badge)
  assert.equal(icon.modeIconSrc.value, proxy + badge)
  fail('https://other.invalid/stale.png')
  assert.equal(icon.modeIconSrc.value, proxy + badge)
  fail(proxy + badge)
  assert.equal(icon.modeIconSrc.value, publicBadge)
  show('ARAM', badge)
  assert.equal(icon.modeIconSrc.value, publicBadge)
  fail(publicBadge)
  assert.equal(icon.modeIconSrc.value, null)
  show('KIWI', null)
  assert.equal(icon.modeIconSrc.value, proxy + badge)
  fail(proxy + badge)
  assert.equal(icon.modeIconSrc.value, publicBadge)
  show('UNKNOWN', badge)
  assert.equal(icon.modeIconSrc.value, null)
})

test('Mini advances the displayed queue clock between reads and resets for the next search', () => {
  const renderer = createNativeRendererConfig({}, stagedSource, outDir).plugins[0]
  const source = renderer.load(renderer.resolveId(MINI_ACTIVITY_MODULE)).replace(/^import .*$/gm, '').replace(/^export /gm, '')
  const script = stripTypeScriptTypes(source, { mode: 'transform' })
  const create = new Function(
    'inject', 'useLeagueClientStore', 'useAutoGameflowStore', 'useInstance', 'AutoGameflowRenderer',
    'useGameResourceProvider', 'ref', 'computed', 'watch', 'useIntervalFn', 'performance',
    `${script}\nreturn useNativeAuxLounge()`
  )
  const view = { value: null }
  const watches = []
  let monotonic = 0
  let active = false
  let tick
  const ui = create(
    () => ({ view }), () => ({}), () => ({ willAcceptAt: 0, willSearchMatch: false }),
    () => ({}), Symbol('flow'), () => ({ assets: { resolve: () => null } }),
    (value) => ({ value }), (getter) => ({ get value() { return getter() } }),
    (source, change, options) => {
      const readers = Array.isArray(source) ? source : [source]
      const read = () => readers.map((entry) => typeof entry === 'function' ? entry() : entry.value)
      let before = read()
      if (options?.immediate) change(Array.isArray(source) ? before : before[0], undefined)
      watches.push(() => {
        const after = read()
        if (after.every((value, index) => value === before[index])) return
        const previous = before
        before = after
        change(Array.isArray(source) ? after : after[0], Array.isArray(source) ? previous : previous[0])
      })
    },
    (update, period) => {
      assert.equal(period, 100)
      tick = update
      return { resume() { active = true; tick() }, pause() { active = false } }
    },
    { now: () => monotonic }
  )
  const show = (phase, queueSeconds, penaltySeconds = null) => {
    view.value = { phase, queueSeconds, estimatedSeconds: 40, penaltySeconds }
    watches.forEach((notify) => notify())
  }
  const advance = (milliseconds) => { monotonic += milliseconds; if (active) tick() }
  const seconds = () => ui.elapsedQueueSeconds?.value ?? ui.lcs.matchmaking.search?.timeInQueue ?? null
  show('Matchmaking', 10)
  assert.equal(seconds(), 10)
  advance(1100)
  assert.equal(seconds(), 11.1)
  advance(1000)
  show('Matchmaking', 12)
  assert.equal(seconds(), 12.1)
  assert.equal(ui.lcs.matchmaking.search.estimatedQueueTime, 40)
  show('ReadyCheck', null)
  assert.equal(active, false)
  assert.equal(seconds(), null)
  show('Matchmaking', 0.4)
  advance(600)
  assert.equal(seconds(), 1)
  show('Matchmaking', 0.1, 2.5)
  assert.equal(seconds(), 0.1)
  advance(1000)
  assert.equal(ui.penaltyTime.value, 1.5)
  advance(8000)
  assert.equal(ui.penaltyTime.value, 0)
  assert.equal(seconds(), 4.1)
  show('Lobby', null, 5)
  assert.equal(ui.penaltyTime.value, 5)
  assert.equal(active, false)
})

test('the Mini requests genuine OP.GG balance data once in standard ARAM selection only', async () => {
  const renderer = createNativeRendererConfig({}, stagedSource, outDir).plugins[0]
  const modulePath = renderer.resolveId(MINI_ACTIVITY_MODULE)
  const source = renderer.load(modulePath).replace(/^import .*$/gm, '').replace(/^export /gm, '')
  const script = stripTypeScriptTypes(source, { mode: 'transform' })
  const row = {
    champion_id: 22, attack_speed: 100, damage_dealt: 105, damage_taken: 100,
    cooldown_reduction: 0, healing: 100, tenacity: 0, shield_amount: 100, energy_regen: 100,
    area_of_effect_damage: 100, default: false
  }
  const create = new Function('inject', 'useExtraAssetsStore', 'watch', 'fetch', `${script}\nreturn useNativeAramBalance()`)
  const mount = (fetch) => {
    const view = { value: null }
    const opgg = { aramBalance: null }
    let change
    create(() => ({ view }), () => ({ opgg }), (get, callback) => { change = () => callback(get()) }, fetch)
    return { opgg, show(phase, gameMode) { view.value = { phase, gameMode }; change() } }
  }
  const calls = []
  const mini = mount(async (url, options) => {
    calls.push({ url, options })
    return { ok: true, json: async () => ({ data: [row, { ...row, champion_id: 55, damage_dealt: '105' }] }) }
  })
  mini.show('Lobby', 'ARAM')
  mini.show('ChampSelect', 'KIWI')
  assert.deepEqual(calls, [])
  mini.show('ChampSelect', 'ARAM')
  await new Promise(setImmediate)
  assert.deepEqual(mini.opgg.aramBalance, [row])
  mini.show('Lobby', 'ARAM')
  mini.show('ChampSelect', 'ARAM')
  assert.equal(calls.length, 1)
  assert.equal(calls[0].url, 'https://lol-api-champion.op.gg/api/contents/aram-balance')
  assert.equal(calls[0].options.credentials, 'omit')
  assert.equal(calls[0].options.referrerPolicy, 'no-referrer')
  assert.equal(calls[0].options.redirect, 'error')

  let attempts = 0
  const offline = mount(async () => { attempts++; throw new Error('offline') })
  offline.show('ChampSelect', 'ARAM')
  await new Promise(setImmediate)
  offline.show('ChampSelect', 'ARAM')
  assert.equal(offline.opgg.aramBalance, null)
  assert.equal(attempts, 1)
})

test('League startup skips the unused upstream logo preference and still loads app state', () => {
  const renderer = createNativeRendererConfig({}, stagedSource, outDir).plugins[0]
  const shard = join(stagedSource, 'src/renderer-shared/shards/app-common')
  const fixture = `import type { SettingUtilsRenderer } from '../setting-utils'
import { APP_COMMON_RENDERER_NAMESPACE, MAIN_SHARD_NAMESPACE } from './context'

export async function syncAppCommonRendererState(
  piniaMobxUtils: PiniaMobxUtilsRenderer,
  settingUtils: SettingUtilsRenderer,
  getVersion: () => Promise<string>
) {
  const store = useAppCommonStore()
  store.version = await getVersion()

  await settingUtils.savedGetterVue(
    APP_COMMON_RENDERER_NAMESPACE,
    'tempAkariSubscriptionInfo',
    () => store.tempAkariSubscriptionInfo,
    (v) => (store.tempAkariSubscriptionInfo = v)
  )

  await piniaMobxUtils.sync(MAIN_SHARD_NAMESPACE, 'state', store)
  await piniaMobxUtils.sync(MAIN_SHARD_NAMESPACE, 'settings', store.settings)
}
`
  const entry = `await syncAppCommonRendererState(this._piniaMobxUtils, this._settingUtils, () =>
      this.getVersion()
    )
    return this._settingUtils.set(MAIN_SHARD_NAMESPACE, 'theme', s)`
  const source = renderer.transform(fixture, join(shard, 'settings-sync.ts'))?.code ?? fixture
  assert.doesNotMatch(source, /tempAkariSubscriptionInfo|settingUtils|APP_COMMON_RENDERER_NAMESPACE/)
  assert.match(source, /store\.version = await getVersion\(\)/)
  assert.match(source, /await piniaMobxUtils\.sync\(MAIN_SHARD_NAMESPACE, 'state', store\)/)
  assert.match(source, /await piniaMobxUtils\.sync\(MAIN_SHARD_NAMESPACE, 'settings', store\.settings\)/)
  const output = renderer.transform(entry, join(shard, 'index.ts')).code
  assert.ok(output.startsWith('await syncAppCommonRendererState(this._piniaMobxUtils, () =>\n      this.getVersion()\n    )'))
  assert.match(output, /prefers-reduced-motion: reduce/)
  assert.match(output, /startViewTransition\(async \(\) => \{ await change\(\) \}\)/)
})

test('later client events take precedence over a delayed initial state', async () => {
  const renderer = createNativeRendererConfig({}, stagedSource, outDir).plugins[0]
  const filename = join(stagedSource, 'src/renderer-shared/shards/pinia-mobx-utils/pinia-state-sync.ts')
  const fixture = `
interface PropConfig {
  raw: boolean
}
class PiniaStateSync {
  constructor(private readonly _context: any) {}
  async sync(namespace: string, stateId: string, store: any) {
    this._context.ipc.onEvent(
      'mobx-utils-main',
      'update',
      (path, value, { action, raw }) => {
        if (action === 'update' || action === 'create') {
          store[path] = value
        } else if (action === 'delete') {
          delete store[path]
        }
      }
    )
    const initial: Record<string, { value: any; config: PropConfig }> = await this._context.ipc.call()
    Object.entries(initial).forEach(([key, { value, config }]) => {
      store[key] = value
    })
  }
}`
  const transformed = renderer.transform(fixture, filename)?.code ?? fixture
  const script = stripTypeScriptTypes(transformed, { mode: 'transform' })
  const PiniaStateSync = new Function(`${script}\nreturn PiniaStateSync`)()
  let onUpdate
  let resolveInitial
  const ipc = {
    onEvent(_namespace, _name, callback) { onUpdate = callback },
    call() { return new Promise((resolve) => { resolveInitial = resolve }) },
  }
  const store = {}
  const pending = new PiniaStateSync({ ipc }).sync('league-client-main', 'gameflow', store)
  onUpdate('phase', 'InProgress', { action: 'update', raw: false, revision: 3 })
  resolveInitial({
    phase: { value: 'ChampSelect', config: { raw: false, revision: 2 } },
    session: { value: null, config: { raw: false, revision: 2 } },
  })
  await pending
  assert.deepEqual(store, { phase: 'InProgress', session: null })
  onUpdate('phase', 'ChampSelect', { action: 'update', raw: false, revision: 2 })
  assert.equal(store.phase, 'InProgress')
  onUpdate('phase', null, { action: 'update', raw: false, revision: 4 })
  assert.equal(store.phase, null)

  const selected = {}
  const selecting = new PiniaStateSync({ ipc }).sync('league-client-main', 'champSelect', selected)
  resolveInitial({
    currentPickableChampionIds: { value: [2, 30], config: { raw: false } },
    gridChampions: { value: [], config: { raw: false } },
  })
  await selecting
  assert.deepEqual(selected.currentPickableChampionIds, new Set([2, 30]))
  assert.deepEqual(selected.gridChampions, [])
  onUpdate('currentBannableChampionIds', [1], { action: 'update', raw: false, revision: 2 })
  assert.deepEqual(selected.currentBannableChampionIds, new Set([1]))
})

test('connects the main title bar drag gesture to the native main window only', () => {
  const renderer = createNativeRendererConfig({}, stagedSource, outDir).plugins[0]
  const component = '<template><div class="shard-area"></div></template>\n<script setup lang="ts">\n</script>'
  const titlebar = join(stagedSource, 'src/renderer/src-main-window/components/titlebar/MainWindowTitlebar.vue')
  const native = renderer.transform(component, titlebar)?.code ?? component
  assert.match(native, /class="shard-area" @mousedown\.self\.left="startNativeDrag"/)
  assert.match(native, /call\('window-manager-main\/main-window', 'startDragging'\)/)
  assert.equal(renderer.transform(component, join(stagedSource, 'other.vue')), undefined)
})

test('the main window handles caption gestures without animated WebView2 drag regions', () => {
  const renderer = createNativeRendererConfig({}, stagedSource, outDir).plugins[0]
  const main = join(stagedSource, 'src/renderer/src-main-window')
  const style = '<template><main /></template>\n<style scoped>main { display: block }</style>'
  const app = renderer.transform(style, join(main, 'App.vue'))?.code ?? style
  assert.match(app, /<style>\s*\*\s*\{[^}]*-webkit-app-region:\s*initial !important;/)
  for (const [file, anchor, modifiers] of [
    ['components/titlebar/PlayerTabsTitle.vue', 'player-tabs-title', 'self.left'],
    ['components/sidebar/Sidebar.vue', 'app-sidebar__logo', 'left']
  ]) {
    const component = `<template><div class="${anchor}"></div></template>\n<script setup lang="tsx">\n</script>`
    const result = renderer.transform(component, join(main, file))?.code ?? component
    assert.ok(result.includes(`@mousedown.${modifiers}="startNativeDrag"`))
    assert.ok(result.includes("'toggleMaximize'"))
  }
})

function nativeUpdateButton() {
  const renderer = createNativeRendererConfig({}, stagedSource, outDir).plugins[0]
  const component = readFileSync(new URL('../LeagueUpdateButton.vue', import.meta.url), 'utf8')
  const filename = join(stagedSource, 'src/renderer/src-main-window/views/league-overview/LeagueUpdateButton.vue')
  const native = renderer.transform(component, filename).code
  const [state, setup] = [...native.matchAll(/<script\b[^>]*>([\s\S]*?)<\/script>/g)]
    .map(([, script]) => script.replace(/^import .*$/gm, ''))
  const script = stripTypeScriptTypes(`${state}
    function instantiateButton(
      onMounted, onBeforeUnmount, defineProps, useAppCommonStore, useSelfUpdateStore,
      useInstance, AkariIpcRenderer, useLeagueClientStore, watch
    ) {
      ${setup}
      return {
        check, openDownload, openInstallConfirmation, cancelInstall, confirmInstall,
        status, update, action, actionError, confirmationVersion, deleteInstaller,
        setAutomaticEnabled, setAutomaticCleanup, automatic, preferenceError
      }
    }
  `, { mode: 'transform' })
  return { native, script }
}

const automaticPreferencesKey = 'hkslgt.toolbox.update.preferences'

function automaticUpdateStorage(saved = null) {
  let raw = saved === null ? null : JSON.stringify(saved)
  return {
    getItem(key) {
      assert.equal(key, automaticPreferencesKey)
      return raw
    },
    setItem(key, value) {
      assert.equal(key, automaticPreferencesKey)
      raw = value
    }
  }
}

function mountUpdateButtons(call, {
  storage = automaticUpdateStorage(),
  setTimer = () => 1,
  clearTimer = () => {},
  client = { connectionState: 'disconnected', gameflow: { phase: null } },
  observe = () => {},
  delay = () => 1,
  cancelDelay = () => {}
} = {}) {
  const { script } = nativeUpdateButton()
  const createButton = new Function(
    'ref', 'computed', 'localStorage', 'setInterval', 'clearInterval', 'setTimeout', 'clearTimeout',
    `${script}\nreturn instantiateButton`
  )(
    (value) => ({ value }),
    (getter) => ({ get value() { return getter() } }),
    storage, setTimer, clearTimer, delay, cancelDelay
  )
  return (autoCheckUpdates) => {
    let mounted
    const button = createButton(
      (callback) => { mounted = callback },
      () => {},
      () => {},
      () => ({ settings: { locale: 'zh-CN' } }),
      () => ({ settings: { autoCheckUpdates } }),
      () => ({ call }),
      {},
      () => client,
      observe
    )
    mounted()
    return button
  }
}

test('native update button offers a confirmation and an independent download action', () => {
  const { native } = nativeUpdateButton()
  assert.doesNotMatch(native, /\bfetch\(|:href=|league-update'/)
  assert.match(native, /type="primary"[\s\S]*?@click="openInstallConfirmation"/)
  assert.match(native, /@click="openDownload"/)
  assert.match(native, /@click="confirmInstall"/)
  assert.match(native, /@click="cancelInstall"/)
  assert.match(native, /v-model:checked="deleteInstaller"/)
  assert.match(native, /一键更新/)
  assert.match(native, /仅下载/)
  assert.match(native, /更新成功后删除本次安装包/)
})

test('the native overview opts into the automatic update controls', () => {
  const renderer = createNativeRendererConfig({}, stagedSource, outDir).plugins[0]
  const overview = readFileSync(new URL('../LeagueOverview.vue', import.meta.url), 'utf8')
  const filename = join(stagedSource, 'src/renderer/src-main-window/views/league-overview/LeagueOverview.vue')
  assert.match(renderer.transform(overview, filename).code, /<LeagueUpdateButton show-automatic-options \/>/)
  const { native } = nativeUpdateButton()
  assert.match(native, /v-if="showAutomaticOptions"/)
  assert.match(native, /@update:value="setAutomaticEnabled"/)
  assert.match(native, /@update:checked="setAutomaticCleanup"/)
})

test('startup and manual checks do not install, and download only uses the checked version', async () => {
  const calls = []
  const availableVersion = '1.0.1-beta.3'
  const mountButton = mountUpdateButtons(async (...args) => {
    calls.push(args)
    if (args[1] === 'check') return { availableVersion }
  })
  const button = mountButton(false)
  await button.confirmInstall()
  await button.openDownload()
  assert.deepEqual(calls, [])

  const automatic = mountButton(true)
  mountButton(true)
  await new Promise(setImmediate)
  assert.equal(automatic.update.value, availableVersion)
  assert.equal(button.update.value, availableVersion)
  assert.equal(automatic.confirmationVersion.value, null)
  assert.deepEqual(calls, [['league-update-main', 'check']])

  await button.check()
  assert.deepEqual(calls, [
    ['league-update-main', 'check'],
    ['league-update-main', 'check']
  ])
  await button.openDownload()
  assert.deepEqual(calls, [
    ['league-update-main', 'check'],
    ['league-update-main', 'check'],
    ['league-update-main', 'openDownload', availableVersion]
  ])
})

test('confirms only the checked version, resets deletion consent on cancel, and prevents duplicates', async () => {
  const availableVersion = '1.0.1-beta.3'
  for (const shouldDelete of [false, true]) {
    const calls = []
    const installation = Promise.withResolvers()
    const mountButton = mountUpdateButtons(async (...args) => {
      calls.push(args)
      if (args[1] === 'check') return { availableVersion }
      return installation.promise
    })
    const button = mountButton(false)
    const otherButton = mountButton(false)
    await button.check()

    button.openInstallConfirmation()
    assert.equal(button.confirmationVersion.value, availableVersion)
    assert.equal(button.deleteInstaller.value, false)
    button.deleteInstaller.value = true
    button.cancelInstall()
    await button.confirmInstall()
    assert.equal(button.confirmationVersion.value, null)
    assert.deepEqual(calls, [['league-update-main', 'check']])

    button.openInstallConfirmation()
    assert.equal(button.deleteInstaller.value, false)
    button.deleteInstaller.value = shouldDelete
    const pending = button.confirmInstall()
    await button.confirmInstall()
    button.cancelInstall()
    assert.equal(button.confirmationVersion.value, availableVersion)
    otherButton.openInstallConfirmation()
    assert.equal(otherButton.confirmationVersion.value, null)
    await otherButton.check()
    await otherButton.openDownload()
    assert.deepEqual(calls, [
      ['league-update-main', 'check'],
      ['league-update-main', 'installUpdate', availableVersion, shouldDelete]
    ])
    installation.resolve()
    await pending
    assert.equal(button.action.value, 'installing')
  }
})

test('an install failure leaves the checked update available for retry or manual download', async () => {
  const availableVersion = '1.0.1-beta.3'
  const calls = []
  const button = mountUpdateButtons(async (...args) => {
    calls.push(args)
    if (args[1] === 'check') return { availableVersion }
    if (args[1] === 'installUpdate') throw new Error('installation rejected')
  })(false)
  await button.check()
  button.openInstallConfirmation()
  await button.confirmInstall()
  assert.equal(button.action.value, null)
  assert.equal(button.actionError.value, 'install')
  assert.equal(button.confirmationVersion.value, null)
  assert.equal(button.update.value, availableVersion)

  await button.openDownload()
  assert.equal(button.actionError.value, null)
  button.openInstallConfirmation()
  await button.confirmInstall()
  assert.deepEqual(calls, [
    ['league-update-main', 'check'],
    ['league-update-main', 'installUpdate', availableVersion, false],
    ['league-update-main', 'openDownload', availableVersion],
    ['league-update-main', 'installUpdate', availableVersion, false]
  ])
})

test('startup stays quiet when no update is available and manual checks report current or failed', async () => {
  let checkFails = false
  const automatic = mountUpdateButtons(async () => {
    if (checkFails) throw new Error('check failed')
    return { availableVersion: null }
  })(true)
  await new Promise(setImmediate)
  assert.equal(automatic.status.value, 'idle')
  assert.equal(automatic.update.value, null)
  await automatic.check()
  assert.equal(automatic.status.value, 'current')
  checkFails = true
  await automatic.check()
  assert.equal(automatic.status.value, 'error')
})

test('explicit opt-in checks immediately, installs without confirmation, and uses a single timer', async () => {
  const calls = []
  const availableVersion = '1.0.1-beta.3'
  const response = Promise.withResolvers()
  const timers = []
  const storage = automaticUpdateStorage()
  const mountButton = mountUpdateButtons(async (...args) => {
    calls.push(args)
    if (args[1] === 'check') return response.promise
  }, {
    storage,
    setTimer: (callback, delay) => timers.push({ callback, delay })
  })
  const button = mountButton(false)
  assert.equal(button.automatic.value.enabled, false)
  assert.equal(button.automatic.value.deleteInstaller, false)
  button.setAutomaticCleanup(true)
  assert.deepEqual(calls, [])
  button.setAutomaticEnabled(true)
  const second = mountButton(false)
  assert.equal(timers.length, 1)
  assert.equal(timers[0].delay, 4 * 60 * 60 * 1000)
  await timers[0].callback()
  assert.deepEqual(calls, [['league-update-main', 'check']])
  response.resolve({ availableVersion })
  await new Promise(setImmediate)
  assert.equal(button.confirmationVersion.value, null)
  assert.equal(second.confirmationVersion.value, null)
  assert.deepEqual(calls, [
    ['league-update-main', 'check'],
    ['league-update-main', 'prepareUpdate', availableVersion],
    ['league-update-main', 'installAutomaticUpdate', availableVersion, true]
  ])
  const saved = JSON.parse(storage.getItem(automaticPreferencesKey))
  assert.equal(saved.enabled, true)
  assert.equal(saved.deleteInstaller, true)
  assert.equal(saved.attempt.version, availableVersion)
})

test('persisted opt-in starts a check on launch and opting out stops the timer and pending install', async () => {
  const calls = []
  const cleared = []
  const response = Promise.withResolvers()
  const storage = automaticUpdateStorage({ enabled: true, deleteInstaller: true, attempt: null })
  let tick
  const mountButton = mountUpdateButtons(async (...args) => {
    calls.push(args)
    return response.promise
  }, {
    storage,
    setTimer: (callback) => { tick = callback; return 1 },
    clearTimer: (timer) => cleared.push(timer)
  })
  const button = mountButton(false)
  assert.deepEqual(calls, [['league-update-main', 'check']])
  button.setAutomaticEnabled(false)
  response.resolve({ availableVersion: '1.0.1-beta.3' })
  await new Promise(setImmediate)
  await tick()
  assert.deepEqual(cleared, [1])
  assert.deepEqual(calls, [['league-update-main', 'check']])
  const reopened = mountUpdateButtons(async (...args) => { calls.push(args) }, { storage })(false)
  assert.equal(reopened.automatic.value.enabled, false)
  assert.equal(reopened.automatic.value.deleteInstaller, true)
  assert.deepEqual(calls, [['league-update-main', 'check']])
})

test('periodic updates respect persisted backoff and explicit manual retry can still install', async () => {
  const calls = []
  const availableVersion = '1.0.1-beta.3'
  const saved = { enabled: true, deleteInstaller: true, attempt: { version: availableVersion, at: Date.now() } }
  let tick
  const button = mountUpdateButtons(async (...args) => {
    calls.push(args)
    if (args[1] === 'check') return { availableVersion }
  }, {
    storage: automaticUpdateStorage(saved),
    setTimer: (callback) => { tick = callback; return 1 }
  })(false)
  await new Promise(setImmediate)
  await tick()
  assert.deepEqual(calls, [
    ['league-update-main', 'check'],
    ['league-update-main', 'check']
  ])
  button.openInstallConfirmation()
  await button.confirmInstall()
  assert.deepEqual(calls.at(-1), ['league-update-main', 'installUpdate', availableVersion, false])

  saved.attempt.at -= 25 * 60 * 60 * 1000
  mountUpdateButtons(async (...args) => {
    calls.push(args)
    if (args[1] === 'check') return { availableVersion }
  }, { storage: automaticUpdateStorage(saved) })(false)
  await new Promise(setImmediate)
  assert.deepEqual(calls.at(-1), ['league-update-main', 'installAutomaticUpdate', availableVersion, true])
})

test('automatic updates wait through the entire match, then recheck once across both overview controls', async () => {
  const client = { connectionState: 'connected', gameflow: { phase: 'Matchmaking' } }
  const storage = automaticUpdateStorage({ enabled: true, deleteInstaller: true, attempt: null })
  const observers = []
  const calls = []
  const mount = mountUpdateButtons(async (_, method, ...args) => {
    calls.push([method, ...args])
    if (method === 'check') return { availableVersion: '1.0.1-beta.4' }
  }, { client, storage, observe: (source, callback) => observers.push(() => callback(source.value)) })
  const button = mount(false)
  mount(false)
  await new Promise(setImmediate)
  for (const phase of ['ReadyCheck', 'ChampSelect', 'GameStart', 'InProgress', 'Reconnect',
    'WatchInProgress', 'WaitingForStats', 'PreEndOfGame', 'EndOfGame', 'TerminatedInError', null, 'unknown']) {
    client.gameflow.phase = phase
    observers.forEach(notify => notify())
    await new Promise(setImmediate)
    assert.deepEqual(calls, [['check']], String(phase))
  }
  assert.equal(button.automatic.value.attempt, null)
  client.gameflow.phase = 'Lobby'
  observers.forEach(notify => notify())
  await new Promise(setImmediate)
  assert.deepEqual(calls, [['check'], ['check'], ['prepareUpdate', '1.0.1-beta.4'],
    ['installAutomaticUpdate', '1.0.1-beta.4', true]])
})

test('busy or opted-out during an automatic download never hands off the installer', async () => {
  for (const optOut of [true, false]) {
    const client = { connectionState: 'connected', gameflow: { phase: 'None' } }
    const download = Promise.withResolvers()
    const calls = []
    const storage = automaticUpdateStorage({ enabled: true, deleteInstaller: false, attempt: null })
    const button = mountUpdateButtons(async (_, method) => {
      calls.push(method)
      if (method === 'check') return { availableVersion: '1.0.1-beta.4' }
      if (method === 'prepareUpdate') return download.promise
    }, { client, storage })(false)
    await new Promise(setImmediate)
    if (optOut) button.setAutomaticEnabled(false)
    else client.gameflow.phase = 'ReadyCheck'
    download.resolve()
    await new Promise(setImmediate)
    assert.deepEqual(calls, ['check', 'prepareUpdate'])
    assert.equal(button.action.value, null)
    assert.equal(JSON.parse(storage.getItem(automaticPreferencesKey)).attempt, null)
  }
})

test('a native idle veto retains consent, allows cancellation and never consumes the retry budget', async () => {
  const storage = automaticUpdateStorage({ enabled: true, deleteInstaller: true, attempt: null })
  const calls = []
  let retry
  const button = mountUpdateButtons(async (_, method) => {
    calls.push(method)
    if (method === 'check') return { availableVersion: '1.0.1-beta.4' }
    if (method === 'installAutomaticUpdate') return { deferred: true }
  }, { storage, delay: callback => { retry = callback; return 1 } })(false)
  await new Promise(setImmediate)
  assert.equal(button.action.value, null)
  assert.equal(button.actionError.value, null)
  assert.equal(button.automatic.value.attempt, null)
  assert.equal(button.automatic.value.deleteInstaller, true)
  button.setAutomaticEnabled(false)
  await retry()
  assert.deepEqual(calls, ['check', 'prepareUpdate', 'installAutomaticUpdate'])
})

test('a queue starting during installer confirmation cannot launch a second installer on return to lobby', async () => {
  const client = { connectionState: 'connected', gameflow: { phase: 'Lobby' } }
  const storage = automaticUpdateStorage({ enabled: true, deleteInstaller: false, attempt: null })
  const calls = []
  let notify
  const button = mountUpdateButtons(async (_, method) => {
    calls.push(method)
    if (method === 'check') return { availableVersion: '1.0.1-beta.4' }
    if (method === 'installAutomaticUpdate') {
      client.gameflow.phase = 'ReadyCheck'
      notify()
      return { interrupted: true }
    }
  }, { client, storage, observe: (_, callback) => { notify = callback } })(false)
  await new Promise(setImmediate)
  assert.equal(button.action.value, null)
  assert.equal(button.actionError.value, 'interrupted')
  assert.equal(JSON.parse(storage.getItem(automaticPreferencesKey)).attempt.version, '1.0.1-beta.4')
  client.gameflow.phase = 'Lobby'
  notify()
  await new Promise(setImmediate)
  assert.deepEqual(calls, ['check', 'prepareUpdate', 'installAutomaticUpdate'])
})

test('a storage failure cannot enable automatic updates or start an unrecorded attempt', async () => {
  const calls = []
  const availableVersion = '1.0.1-beta.3'
  const storage = automaticUpdateStorage()
  const setItem = storage.setItem
  storage.setItem = () => { throw new Error('storage unavailable') }
  const button = mountUpdateButtons(async (...args) => {
    calls.push(args)
    if (args[1] === 'check') return { availableVersion }
  }, { storage })(false)
  button.setAutomaticEnabled(true)
  assert.deepEqual(calls, [])
  assert.equal(button.automatic.value.enabled, false)
  assert.equal(button.preferenceError.value, true)

  setItem(automaticPreferencesKey, JSON.stringify({ enabled: true, deleteInstaller: false }))
  const reopened = mountUpdateButtons(async (...args) => {
    calls.push(args)
    if (args[1] === 'check') return { availableVersion }
  }, { storage })(false)
  await new Promise(setImmediate)
  assert.deepEqual(calls, [['league-update-main', 'check']])
  assert.equal(reopened.automatic.value.enabled, true)
  assert.equal(reopened.preferenceError.value, true)
})
