<template>
  <div class="live-lineup">
    <main>
      <header>
        <h1>{{ english ? 'Team composition' : '实时阵容分析' }}</h1>
        <span class="phase">{{ english ? 'In a match' : '对局进行中' }}</span>
      </header>
      <div class="teams">
        <section v-for="(team, index) in stats.teams" :key="index" :class="{ second: index }">
          <h2>{{ team.name }}
            <small v-if="team.members.length">
              {{ english ? 'Roles known' : '已识别职业' }} {{ team.covered }}/{{ team.members.length }}
            </small>
          </h2>
          <div v-for="(member, slot) in team.members" :key="slot" class="member"
            :class="{ matched: selected && member.roles.includes(selected) }">
            <LcuImage v-if="member.id" class="portrait" :src="championIconUri(member.id)" alt="" />
            <span v-else class="portrait" aria-hidden="true">?</span>
            <strong>{{ member.name }}</strong>
            <b v-if="member.self">{{ english ? 'You' : '本人' }}</b>
            <span class="tags">{{ member.roles.map(r => roleLabels[r][english ? 1 : 0]).join(' / ') || '—' }}</span>
          </div>
          <p v-if="!team.members.length" role="status">{{ english ? 'Waiting for roster' : '正在等待客户端同步阵容' }}</p>
        </section>
      </div>
      <section>
        <h2>{{ english ? 'Role comparison' : '职业分布' }}
          <small>{{ english ? 'Select a role to highlight champions' : '点击职业高亮对应英雄' }}</small>
        </h2>
        <div class="roles">
          <button v-for="row in stats.breakdown" :key="row.role" type="button" :data-role="row.role"
            :aria-pressed="selected === row.role"
            :aria-label="row.label + ' · ' + stats.teams.map((t,i) => t.name + ' ' + value(row.counts[i],i)).join(' · ')"
            @click="selected = selected === row.role ? null : row.role">
            <strong>{{ value(row.counts[0],0) }}</strong>{{ row.label }}<strong>{{ value(row.counts[1],1) }}</strong>
            <span class="bars" aria-hidden="true">
              <i v-for="(count, i) in row.counts" :key="i" :style="{ '--fill': (100 * count / scale) + '%' }"></i>
            </span>
          </button>
        </div>
        <p>{{ english ? 'Champions count once for each role in the client catalog.' : '按客户端英雄目录统计，多职业英雄会分别计入各项。' }}
          <template v-if="stats.teams.some(t => !t.complete)">{{ english ? 'Only known roles are counted.' : '资料不全时只统计已识别的职业。' }}</template>
        </p>
      </section>
    </main>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue'
import LcuImage from '@renderer-shared/components/LcuImage.vue'
import { championIconUri } from '@renderer-shared/shards/league-client/game-data-assets'
import { useLeagueClientStore } from '@renderer-shared/shards/league-client/store'
import { analyzeLineup, roleLabels, type NativeLineup, type Role } from './lineup'

const props = defineProps<{ lineup: NativeLineup; english: boolean }>()
const client = useLeagueClientStore()
const selected = ref<Role | null>(null)
const stats = computed(() => analyzeLineup(props.lineup, client.gameData.champions, props.english))
const scale = computed(() => Math.max(1, ...stats.value.teams.map(t => t.members.length)))
function value(count: number, index: number) {
  return stats.value.teams[index].covered ? count : '—'
}
</script>

<style scoped>
.live-lineup {
  height: 100%; overflow: auto; color: var(--hk-ink); container-type: inline-size;
}
main { max-width: 1056px; margin: auto; padding: clamp(14px, 3cqw, 32px); }
header, h2, .member, .phase { display: flex; align-items: center; gap: 10px; }
header, h2 { justify-content: space-between; }
header { margin-bottom: 18px; }
h1, h2, p { margin: 0; }
h1 { font-size: 24px; font-weight: 700; }
h2 { font-size: 16px; font-weight: 650; margin-bottom: 10px; flex-wrap: wrap; }
small, p, .tags { font-size: 13px; font-weight: 400; color: var(--hk-muted); }
p { margin-top: 12px; }
.phase { font-weight: 600; font-size: 13px; color: var(--hk-positive); gap: 7px; }
.phase::before { content: ''; width: 8px; height: 8px; background: currentColor; border-radius: 50%; }
.teams, .roles { display: grid; grid-template-columns: repeat(2,minmax(0,1fr)); gap: 14px; }
.teams { margin-bottom: 16px; }
section {
  padding: var(--hk-pad); background: var(--hk-glass), var(--hk-panel);
  box-shadow: var(--hk-bevel); border-radius: var(--hk-corner);
}
.teams h2, button strong { color: var(--hk-win); }
.teams .second h2, button strong:last-of-type { color: var(--hk-loss); }
.member { min-height: clamp(50px, 7.6vh, 76px); padding: 5px 8px; box-sizing: border-box; }
.member + .member { border-top: 1px solid var(--hk-line); }
.member.matched, button[aria-pressed=true] {
  background: var(--hk-tint); box-shadow: inset 0 0 0 1px var(--hk-action); border-radius: var(--hk-radius);
}
.portrait {
  display: grid; place-items: center; width: clamp(34px, 4.6cqw, 48px); aspect-ratio: 1;
  flex: none; border-radius: 26%; background: var(--hk-hover);
}
.member strong { font-size: 15px; overflow-wrap: anywhere; }
.member b { font-size: 12px; flex: none; color: var(--hk-action); background: var(--hk-tint); padding: 2px 6px; border-radius: 6px; }
.tags { margin-left: auto; text-align: right; }
.roles { grid-template-columns: repeat(6,minmax(0,1fr)); gap: 8px; }
button {
  color: inherit; display: grid; grid-template-columns: auto 1fr auto; align-items: center; gap: 6px;
  background: var(--hk-hover); padding: 10px 12px; border: 0; border-radius: var(--hk-radius);
  font-size: 13px; font-weight: 550; cursor: pointer;
}
button:hover { background: var(--hk-tint); }
button strong { font-size: 17px; }
.bars { grid-column: 1/-1; display: flex; gap: 3px; }
i { flex: 1; display: flex; background: var(--hk-line); border-radius: 4px; }
i:first-child { justify-content: end; }
i::before { content: ''; width: var(--fill); height: 4px; border-radius: inherit; background: var(--hk-win); }
i + i::before { background: var(--hk-loss); }
@container (max-width: 840px) {
  .roles { grid-template-columns: repeat(3,minmax(0,1fr)); }
  .member { gap: 6px; padding-inline: 4px; }
  .member strong { font-size: 14px; }
  .tags, small { font-size: 12px; }
}
@container (max-width: 475px) {
  .teams { grid-template-columns: 1fr; }
  .roles { grid-template-columns: repeat(2,minmax(0,1fr)); }
}
@media (max-height: 720px) {
  main { padding: 12px; }
  section { padding-block: 10px; }
  h1 { font-size: 20px; }
  header, .teams { margin-bottom: 10px; }
  h2 { margin-bottom: 5px; font-size: 15px; }
  .member { min-height: 40px; padding-block: 3px; }
  .portrait { width: 32px; }
  button { padding-block: 5px; gap: 3px; }
  p { font-size: 12px; margin-top: 7px; }
}
</style>
