import { readFileSync } from 'node:fs'
import { join } from 'node:path'

export const MINI_ACTIVITY_MODULE = 'virtual:mgs-league-mini-activity'
export const MINI_CHAMPION_REFERENCE_MODULE = 'virtual:mgs-league-mini-champion-reference'

const scopedClient = [
  "import { useLeagueClientStore } from '@renderer-shared/shards/league-client/store'",
  `import { useNativeAuxClient, useNativeAuxActivity } from '${MINI_ACTIVITY_MODULE}'`
]

const miniGlass = readFileSync(new URL('./mini-glass.css', import.meta.url), 'utf8')

const miniPatches = {
  'App.vue': [
    ['</style>', '\n' + miniGlass + '</style>']
  ],
  'components/AuxWindowTitlebar.vue': [
    ["{{ t('appName', { ns: 'common' }) }} - Mini", "HKsLGT · Mini"],
    ['class="relative z-10000000', 'class="mini-titlebar relative z-10000000'],
    ['<span class="text-xs text-black/90 dark:text-white/90"', '<span class="mini-title text-xs text-black/90 dark:text-white/90"'],
    ['      <div\n        :title="aws.settings.pinned', '      <button\n        type="button"\n        :aria-pressed="aws.settings.pinned"\n        :aria-label="aws.settings.pinned ? t(\'auxWindow.titlebar.unpin\') : t(\'auxWindow.titlebar.pin\')"\n        :title="aws.settings.pinned'],
    ...['minimize', 'close'].map(action => {
      const label = "t('auxWindow.titlebar." + action + "')"
      const anchor = '\n        v-if="!as.isMacOS"\n        :title="' + label + '"'
      return ['      <div' + anchor, '      <button type="button" :aria-label="' + label + '"' + anchor]
    }),
    ...[
      '<NIcon><PinFilledIcon /></NIcon>',
      '<NIcon class="rotate-90"><DividerShort20RegularIcon /></NIcon>',
      '<NIcon><CloseIcon /></NIcon>'
    ].map(icon => [icon + '\n      </div>', icon + '\n      </button>']),
    ['class="flex h-full w-11.25 cursor-pointer items-center justify-center text-xs text-black/80 transition-all [-webkit-app-region:no-drag] active:brightness-80', 'class="mini-window-button flex h-full w-11.25 cursor-pointer items-center justify-center text-xs text-black/80 transition-all [-webkit-app-region:no-drag] active:brightness-80'],
    ['class="flex h-full w-11.25 cursor-pointer items-center justify-center text-xs text-black/80 transition-all [-webkit-app-region:no-drag] hover:bg-black/20', 'class="mini-window-button flex h-full w-11.25 cursor-pointer items-center justify-center text-xs text-black/80 transition-all [-webkit-app-region:no-drag] hover:bg-black/20'],
    ['class="flex h-full w-11.25 cursor-pointer items-center justify-center text-xs transition-all [-webkit-app-region:no-drag] hover:bg-red-600', 'class="mini-window-button mini-window-button--close flex h-full w-11.25 cursor-pointer items-center justify-center text-xs transition-all [-webkit-app-region:no-drag] hover:bg-red-600']
  ],
  'views/Indicator.vue': [
    ['  <KeepAlive>', '  <div class="aux-activity h-full" :data-phase="view?.phase">\n    <KeepAlive>'],
    ['  </KeepAlive>', '    </KeepAlive>\n  </div>']
  ],
  'views/ChampSelect.vue': [
    // Keep frequent actions above the optional progress, automation and skin cards.
    ['    <ChampSelectOperations />\n', ''],
    ['<ChampSelectActions style="margin-bottom: 4px" />', `<ChampSelectOperations />
    <template v-if="!view?.championId || view?.localActions?.some(a => !a.completed)">
      <ChampSelectActions style="margin-bottom: 4px" />
    </template>`],
    ['<NScrollbar class="box-border px-3 py-2">', '<NScrollbar class="mini-champion-view box-border px-3 py-2">'],
    ['    <BenchChampionsMini style="margin-bottom: 4px" />', `    <section v-if="view?.team?.length" class="mini-team" aria-labelledby="mini-team-heading">
      <h2 id="mini-team-heading" class="mini-section-title">{{ chinese ? '我方阵容' : 'Team' }}</h2>
      <ul class="grid grid-cols-5 gap-1">
        <li
          v-for="member in view.team"
          :key="member.cellId"
          class="mini-team-member flex min-w-0 flex-col items-center rounded-sm p-1"
          :class="{ 'bg-blue-500/10': member.isLocal }"
          :data-cell-id="member.cellId"
          :data-local="member.isLocal"
        >
          <div class="flex flex-col items-center gap-0.5">
            <ChampionIcon
              v-if="member.championId"
              class="mini-team-champion size-6 shrink-0 rounded-sm"
              :champion-id="member.championId"
              :data-champion-id="member.championId"
              role="img"
              :aria-label="resources.champions.name(member.championId)"
            />
            <span
              v-else
              class="mini-team-champion-empty size-6 shrink-0 rounded-sm bg-gray-500/20"
              role="img"
              :aria-label="chinese ? '尚未选择英雄' : 'No champion selected'"
            />
            <div class="mini-team-spells flex items-center gap-0.5">
              <template v-for="(spell, slot) in member.spells" :key="slot">
                <span v-if="spell" class="mini-team-spell" :data-spell-id="spell" :title="resources.summonerSpells.name(spell)">
                  <SummonerSpellDisplay :size="16" :spell-id="spell" :alt="resources.summonerSpells.name(spell)" disable-popover />
                </span>
              </template>
            </div>
          </div>
          <span v-if="member.isLocal" class="mini-team-name">{{ chinese ? '自己' : 'You' }}</span>
          <span
            v-else-if="member.championId"
            class="mini-team-name truncate"
            :title="resources.champions.name(member.championId)"
          >{{ resources.champions.name(member.championId) }}</span>
        </li>
      </ul>
    </section>
    <BenchChampionsMini style="margin-bottom: 4px" />`],
    ["import { NScrollbar } from 'naive-ui'", `import { NScrollbar } from 'naive-ui'
import ChampionIcon from '@renderer-shared/components/widgets/ChampionIcon.vue'
import SummonerSpellDisplay from '@renderer-shared/components/widgets/SummonerSpellDisplay.vue'
import { useGameResourceProvider } from '@renderer-shared/providers/game-resource'
import { useNativeAuxActivity } from '${MINI_ACTIVITY_MODULE}'

const { view, chinese } = useNativeAuxActivity()
const resources = useGameResourceProvider()`]
  ],
  'views/Lounge.vue': [
    ['<div class="relative box-border flex h-full flex-col items-center justify-center p-3">', '<div class="mini-lounge relative box-border flex h-full flex-col items-center justify-center p-3">'],
    [`      <LcuImage
        v-if="lcs.gameflow.session?.map?.assets?.['game-select-icon-hover']"
        class="mb-4 h-16 w-16"
        :src="lcs.gameflow.session?.map?.assets?.['game-select-icon-hover']"
      />`, `      <img
        v-if="modeIconSrc"
        :key="modeIconSrc"
        :crossorigin="modeIconSrc.startsWith('https:') ? 'anonymous' : undefined"
        referrerpolicy="no-referrer"
        :src="modeIconSrc"
        alt=""
        class="mode-icon block mb-4 h-16 w-16"
        @dragstart.prevent
        @error="handleModeIconError"
      />`],
    ['v-else-if="lcs.matchmaking.readyCheck?.playerResponse === \'Accepted\'">\n          <span class="mb-2', 'v-else-if="lcs.matchmaking.readyCheck?.playerResponse === \'Accepted\'">\n          <span class="ready-response mb-2'],
    ['          v-if="lcs.matchmaking.search"', '          class="queue-time"\n          v-if="lcs.matchmaking.search"'],
    ['          class="mb-2 text-[13px] text-gray-500 dark:text-gray-400"\n          class="queue-time"', '          class="queue-time mb-2 text-[13px] text-gray-500 dark:text-gray-400"'],
    [':loading="isCancelingSearching"', ':loading="pending"'],
    ['@click="() => handleCancelSearching()"', 'data-action="cancel-matchmaking" @click="() => handleCancelSearching()"'],
    ...[10, 12].flatMap((indent) => [
      ['primary', 'Accept', 'accept'], ['warning', 'Decline', 'decline']
    ].map(([type, action, selector]) => {
      const prefix = '\n' + ' '.repeat(indent) + `<NButton type="${type}" secondary size="tiny"`
      const click = ` @click="() => handle${action}()">`
      return [prefix + click, prefix + ` :disabled="pending" data-action="${selector}-ready-check"` + click]
    }))
  ],
  'components/BenchChampionsMini.vue': [
    ['<NCard size="small" v-if="combinedChampions && gameMode">', '<NCard class="mini-bench-card" size="small" v-if="combinedChampions || lcs.champSelect.currentChampion || view?.subsetChampionIds?.length">'],
    ['<div class="flex items-center justify-center">\n      <div class="flex flex-col items-center gap-1">', `<div class="mini-bench-layout">
      <div class="mini-bench-header">
        <h2 class="mini-section-title">
          {{ combinedChampions ? (chinese ? '备战席' : 'Bench') : (chinese ? '当前英雄' : 'Current champion') }}
        </h2>
        <MiniChampionReference
          :view="view"
          :champions="lcs.gameData.champions"
          :can-choose="canChooseCard"
          :chinese="chinese"
        />
        <div class="mini-current">
          <span v-if="lcs.champSelect.currentChampion" class="mini-current-name truncate">
            {{ lcs.gameData.championName(lcs.champSelect.currentChampion) }}
          </span>`],
    ['<!-- 新版大乱斗将不再有 Reroll 机制 -->\n        <div class="flex gap-1">', '<div class="mini-rerolls">'],
    ['      <NDivider vertical />', '      </div>'],
    ["import { NButton, NCard, NDivider, NIcon, NTooltip, useMessage } from 'naive-ui'", "import { NButton, NCard, NIcon, NTooltip, useMessage } from 'naive-ui'"],
    ['v-for="_i of Math.max(10 - combinedChampions.length, 0)"\n          class="size-8 rounded-sm', 'v-for="_i of Math.max(10 - combinedChampions.length, 0)"\n          aria-hidden="true"\n          class="mini-empty-slot size-8 rounded-sm'],
    [scopedClient[0], `import { useNativeAuxClient, useNativeAuxActivity, useNativeAramBalance } from '${MINI_ACTIVITY_MODULE}'
import MiniChampionReference from '${MINI_CHAMPION_REFERENCE_MODULE}'`],
    ['const lcs = useLeagueClientStore()', 'const lcs = useNativeAuxClient()\nconst { view, chinese, pending, selectionBlocked, run } = useNativeAuxActivity()\nconst cardBlocked = computed(() => lcs.champSelect.currentChampion ? view.value?.benchSwapActionable !== true : view.value?.firstPickActionId == null)\nuseNativeAramBalance()'],
    ["import { LeagueClientRenderer } from '@renderer-shared/shards/league-client'\n", ''],
    ['const lc = useInstance(LeagueClientRenderer)\n', ''],
    ['class="size-9 cursor-default rounded-full', 'class="current-champion size-9 cursor-default rounded-full'],
    ['            <ChampionIcon\n              class="current-champion', '            <ChampionIcon\n              v-if="lcs.champSelect.currentChampion || !selectionBlocked"\n              class="current-champion'],
    [':champion-id="lcs.champSelect.currentChampion || -1"', ':champion-id="lcs.champSelect.currentChampion || -1" :data-champion-id="lcs.champSelect.currentChampion"'],
    ['<div class="grid grid-cols-5 gap-1">', '<div v-if="combinedChampions" class="bench grid grid-cols-5 gap-1">'],
    ['if (!lcs.champSelect.session?.benchEnabled) {',
      'if (!lcs.champSelect.session?.benchEnabled && !lcs.champSelect.session?.benchChampions?.length) {'],
    ['class="size-8 cursor-pointer rounded-sm', 'class="size-8'],
    ['const originalBenchChampions = lcs.champSelect.session.benchChampions || []',
      'const originalBenchChampions = (lcs.champSelect.session.benchChampions || []).filter(c => c.championId !== lcs.champSelect.currentChampion)'],
    ['  if (!championId || !lcs.champSelect.session) {',
      '  if (!championId || !lcs.champSelect.session || championId === lcs.champSelect.currentChampion) {'],
    ['const isSwappingOrPicking = ref(false)', `const isSwappingOrPicking = ref(false)
const canChooseCard = (championId: number) =>
  !pending.value && !cardBlocked.value && lcs.champSelect.session?.benchEnabled === true &&
  canUseBench.value && isChampionSwappable(championId)
const rerollBlocked = computed(() =>
  pending.value || selectionBlocked.value || !lcs.champSelect.session?.allowRerolling ||
  rerollsRemaining.value === 0 || isRerolling.value)`],
    ['const handleReroll = async (grabBack = false) => {\n  if (isRerolling.value) {',
      'const handleReroll = async (grabBack = false) => {\n  if (rerollBlocked.value) {'],
    [':disabled="rerollsRemaining === 0 || isRerolling"\n            size="tiny"', ':disabled="rerollBlocked"\n            size="tiny"'],
    [':disabled="rerollsRemaining === 0 || isRerolling"\n            @click="() => handleReroll(true)"', ':disabled="rerollBlocked"\n            @click="() => handleReroll(true)"'],
    ['            :title="\n              t(\'auxWindow.championBench.reroll\'', '            data-action="reroll"\n            :title="\n              t(\'auxWindow.championBench.reroll\''],
    ['            :title="\n              t(\'auxWindow.championBench.charity\'', '            data-action="charity-reroll"\n            :title="\n              t(\'auxWindow.championBench.charity\''],
    [`                  'cursor-not-allowed grayscale-[0.8]':
                    !isChampionSwappable(c.championId) || !canUseBench`, `                  'cursor-pointer': canChooseCard(c.championId),
                  'cursor-not-allowed': !canChooseCard(c.championId),
                  'grayscale-[0.8]':
                    (view?.pickableChampionIds != null && !isChampionSwappable(c.championId)) ||
                    (view?.timerPhase && !canUseBench)`],
    [`              :champion-id="c.championId"
              @click="() => handleBenchSwapOrPick(c.championId)"
              @click.right="handleBenchSwapOrPick(c.championId, false)"`, `              :stretched="false"
              :champion-id="c.championId"
              :data-champion-id="c.championId"
              :aria-label="lcs.gameData.championName(c.championId)"
              :aria-disabled="!canChooseCard(c.championId)"
              :tabindex="canChooseCard(c.championId) ? 0 : -1"
              role="button"
              @click="() => handleBenchSwapOrPick(c.championId)"
              @keydown.enter.prevent="handleBenchSwapOrPick(c.championId)"
              @keydown.space.prevent="handleBenchSwapOrPick(c.championId)"
              @contextmenu.prevent="handleBenchSwapOrPick(c.championId, false)"`],
    ['  if (!isChampionSwappable(championId)) {', '  if (!canChooseCard(championId)) {'],
    [`      const firstPickAction = lcs.champSelect
        .session!.actions.flat()
        .find(
          (a) =>
            a.type === 'pick' &&
            !a.completed &&
            a.actorCellId === lcs.champSelect.session!.localPlayerCellId
        )

      if (firstPickAction) {
        await lc.api.champSelect.pickOrBan(championId, complete, 'pick', firstPickAction.id)
      }`, "      await run('chooseChampion', championId, complete)"],
    ['      await lc.api.champSelect.benchSwap(championId)', "      await run('swapBenchChampion', championId)"],
    [`    const prevId = lcs.champSelect.currentChampion

    await lc.api.champSelect.reroll()

    // 使用一个简短的延时来实现，simple workaround
    if (grabBack && prevId !== null) {
      window.setTimeout(async () => {
        if (combinedChampions.value) {
          await handleBenchSwapOrPick(prevId)
        }
      }, 25)
    }`, "    await run(grabBack ? 'charityReroll' : 'reroll')"]
  ],
  'components/ChampSelectActions.vue': [
    [scopedClient[0], `import { useNativeAuxClient } from '${MINI_ACTIVITY_MODULE}'`],
    ['const lcs = useLeagueClientStore()', 'const lcs = useNativeAuxClient()']
  ],
  'components/LoungeOperations.vue': [
    ['<NCard size="small">', '<NCard class="mini-room-operations" size="small">'],
    scopedClient,
    ['const lcs = useLeagueClientStore()', 'const lcs = useNativeAuxClient()\nconst { pending, withFeedback } = useNativeAuxActivity()'],
    ...Object.entries({
      autoAcceptEnabled: ['val', 'setAutoAcceptEnabled', 'val'],
      autoMatchmakingEnabled: ['val', 'setAutoMatchmakingEnabled', 'val'],
      autoMatchmakingMinimumMembers: ['val', 'setAutoMatchmakingMinimumMembers', 'val || 1'],
      autoMatchmakingDelaySeconds: ['value', 'setAutoMatchmakingDelaySeconds', 'value || 0'],
      autoMatchmakingWaitForInvitees: ['val', 'setAutoMatchmakingWaitForInvitees', 'val']
    }).flatMap(([key, [argument, action, value]]) => [
      [`:value="agfs.settings.${key}"`, `:disabled="pending" data-setting="${key}" :value="agfs.settings.${key}"`],
      [`@update:value="(${argument}) => agf.${action}(${value})"`, `@update:value="(${argument}) => withFeedback(() => agf.${action}(${value}))"`]
    ])
  ],
  'components/ChampSelectOperations.vue': [
    ['<NCard v-if="!isCustomGame" size="small">', '<NCard v-if="!isCustomGame" class="mini-select-operations" size="small">'],
    ...['dodge', 'temporarilyDisabled'].map(action => {
      const row = '    <div class="flex h-6 items-center not-last:mb-0.5" v-if="!isCustomGame">'
      const label = '\n      <span class="flex-1 text-xs text-black/70 dark:text-white/70">{{\n        t(\'auxWindow.champSelect.operations.' + action + '.label\')'
      return [row + label, row.replace('class="flex', 'class="mini-option flex') + label]
    }),
    ['@positive-click="dodgeLoop"', `@positive-click="() => run('leaveGame')"`],
    [':disabled="isLoopingDodge"\n        :negative-text', ':disabled="pending || selectionBlocked"\n        :negative-text'],
    [':disabled="isLoopingDodge">', ':disabled="pending || selectionBlocked" data-action="leave-game">'],
    ["            <template v-if=\"iteration\">({{ iteration >= 1000 ? '999+' : iteration }})</template>\n", ''],
    [`      <NButton
        v-if="isLoopingDodge"
        size="tiny"
        type="warning"
        secondary
        @click="isLoopingDodge = false"
      >
        {{ t('auxWindow.champSelect.operations.dodge.cancel') }}
      </NButton>
`, ''],
    ['@update:value="(val) => as.setTemporarilyDisabled(val)"', `:disabled="pending || selectionBlocked" data-action="pause-auto-select" @update:value="(val) => run('pauseAutoSelect', val)"`]
  ],
  'components/SkinSelectionMini.vue': [
    ['v-if="aws.settings.showSkinSelector && lcs.champSelect.currentChampion && skinOptions.length"', 'v-if="showSkinSelector && skinOptions.length"'],
    [':value="lcs.champSelect.skinSelectorInfo?.selectedSkinId"', ':value="view?.selectedSkinId ?? undefined"'],
    [':loading="isSettingSkin"', ':loading="pending" :disabled="pending || selectionBlocked || view?.skinSelectionDisabled" data-action="select-skin"']
  ]
}

const setupScripts = {
  'views/Indicator.vue': ['const currentPage = computed(', `
import { computed } from 'vue'
import { provideNativeAuxActivity } from '${MINI_ACTIVITY_MODULE}'

import ChampSelect from './ChampSelect.vue'
import Lounge from './Lounge.vue'
import Placeholder from './Placeholder.vue'

const { view } = provideNativeAuxActivity()
const currentPage = computed(() => {
  if (!view.value) return 'placeholder'
  return view.value.phase === 'ChampSelect' ? 'champ-select' : 'lounge'
})
`],
  'views/Lounge.vue': ["const handleAccept = async () =>", `
import LoungeOperations from '@aux-window/components/LoungeOperations.vue'
import { useTranslation } from 'i18next-vue'
import { NButton } from 'naive-ui'
import { useNativeAuxLounge } from '${MINI_ACTIVITY_MODULE}'

const { t } = useTranslation()
const {
  lcs, agfs, pending, elapsedQueueSeconds, penaltyTime, penaltyTotalTime, willAcceptIn, willSearchMatchIn,
  modeIconSrc, handleModeIconError,
  handleAccept, handleDecline, handleCancelAutoAccept, handleCancelAutoSearchMatch, handleCancelSearching
} = useNativeAuxLounge()

const formatMapModeText = () => {
  const session = lcs.gameflow.session
  const queue = session?.gameData.queue.name || t('auxWindow.lounge.panel.gameMode')
  const map = session?.map.name || t('auxWindow.lounge.panel.map')
  return map === queue ? queue : queue + ' · ' + map
}

const formatMatchmakingSearchText = (search: NonNullable<typeof lcs.matchmaking.search>) => {
  const elapsed = (elapsedQueueSeconds.value ?? search.timeInQueue).toFixed(1) + ' s'
  const wait = penaltyTime.value
  const penalty = penaltyTotalTime.value
  if (wait != null && ((penalty ?? 0) > 0 || wait > 0)) {
    const remaining = t('auxWindow.lounge.panel.wait') + ' ' + Number(wait.toFixed(1)) + ' s'
    return penalty != null && penalty > 0 ? remaining + ' (' + Number(penalty.toFixed(1)) + ' s)' : remaining
  }
  const cap = agfs.settings.autoMatchmakingEnabled &&
    agfs.settings.autoMatchmakingRematchStrategy === 'fixed-duration'
    ? ' (' + t('auxWindow.lounge.panel.atMost') + ' ' + agfs.settings.autoMatchmakingRematchFixedDuration + ' s)'
    : ''
  return elapsed + cap + (search.estimatedQueueTime == null ? '' : ' / ' + search.estimatedQueueTime.toFixed(1) + ' s')
}
`],
  'components/ChampSelectOperations.vue': ['const dodgeLoop = async () =>', `
import { useAutoSelectStore } from '@renderer-shared/shards/auto-select/store'
import { useTranslation } from 'i18next-vue'
import { NButton, NCard, NPopconfirm, NSwitch } from 'naive-ui'
import { useNativeAuxActivity } from '${MINI_ACTIVITY_MODULE}'

const { t } = useTranslation()
const as2 = useAutoSelectStore()
const isCustomGame = false
const { pending, selectionBlocked, run } = useNativeAuxActivity()
`],
  'components/SkinSelectionMini.vue': ['getCarouselSkins()', `
import LcuImage from '@renderer-shared/components/LcuImage.vue'
import { useAuxWindowStore } from '@renderer-shared/shards/window-manager/store'
import { useTranslation } from 'i18next-vue'
import { NCard, NSelect, type SelectRenderLabel, type SelectRenderTag } from 'naive-ui'
import { computed } from 'vue'
import { useNativeAuxActivity } from '${MINI_ACTIVITY_MODULE}'

const { t } = useTranslation()
const { view, pending, selectionBlocked, run } = useNativeAuxActivity()
const aws = useAuxWindowStore()
const showSkinSelector = computed(() => aws.settings.showSkinSelector && view.value?.skinSelectorAvailable === true)
const skinOptions = computed(() => (view.value?.skins ?? []).map((skin) => ({
  label: skin.name, value: skin.id, previewPath: skin.previewPath
})))
const renderLabel: SelectRenderLabel = (option) => (
  <div class="flex items-center justify-center gap-2 px-1 py-0.5">
    {typeof option.previewPath === 'string' && <LcuImage src={option.previewPath} class="h-5 w-9 rounded-[2px] object-contain" />}
    <div class="overflow-hidden text-xs text-ellipsis whitespace-nowrap text-black/70 dark:text-white/70" title={String(option.label)}>{option.label}</div>
  </div>
)
const renderTag: SelectRenderTag = ({ option }) => <span class="text-xs text-black/70 dark:text-white/70">{option.label}</span>
const handleSetSkin = (skinId: number) => run('selectSkin', skinId)
`]
}

export function patchNativeMini(code, filename, rendererRoot, replaceOnce) {
  const root = join(rendererRoot, 'src-aux-window').replaceAll('\\', '/') + '/'
  if (!filename.startsWith(root)) return code
  const relative = filename.slice(root.length)
  const patches = miniPatches[relative]
  if (!patches) return code
  code = code.replaceAll('\r\n', '\n')
  for (const [anchor, replacement] of patches) {
    code = replaceOnce(code, anchor, replacement, filename)
  }
  if (setupScripts[relative]) {
    const [anchor, script] = setupScripts[relative]
    const block = code.match(/(<script setup lang="tsx?">)([\s\S]*?)<\/script>/)
    if (!block?.[2].includes(anchor)) throw new Error(`Unexpected Mini component script in ${filename}`)
    code = replaceOnce(code, block[0], `${block[1]}${script}</script>`, filename)
  }
  return code
}
