<template>
  <NPopover :delay="100" :disabled="editing" :keep-alive-on-hover="true">
    <template #trigger>
      <button type="button" class="note-button" :class="{ tagged: note }" :aria-label="label"
        @click.stop="open">{{ note ? (english ? 'Tagged' : '已标记') : (english ? 'Note' : '备注') }}</button>
    </template>
    <div class="note-preview">
      <small>{{ note ? (english ? 'My note' : '我的备注') : label }}</small>
      <div v-if="note">{{ note }}</div>
    </div>
  </NPopover>
  <NModal :show="editing" preset="card" :title="label" class="native-note"
    :style="{ width:'420px', maxWidth:'94vw' }" :mask-closable="false" :closable="!saving"
    :close-on-esc="!saving" @update:show="v => { if (!saving) editing = v }" @after-enter="editor?.focus()">
    <form class="note-form" @submit.prevent="submit(false)">
      <textarea ref="editor" class="note-input" rows="4" v-model="draft"
        :aria-label="label" :disabled="saving" :aria-invalid="size > 500"
        :placeholder="english ? 'What should you remember next time?' : '下次遇到这位玩家时，想提醒自己什么？'"
        @keydown="shortcut" />
      <div class="note-hint">
        <span>{{ english ? 'Only on this device and account' : '仅当前账号在本机可见' }}</span>
        <span :class="{ danger: size > 500 }">{{ size }} / 500</span>
      </div>
      <div class="suggestions">
        <button v-for="phrase in phrases" :key="phrase" type="button" :disabled="saving || count(draft + addition(phrase)) > 500"
          @click="append(phrase)">{{ phrase }}</button>
      </div>
      <p v-if="error" role="alert">{{ error }}</p>
      <p v-if="confirmDelete" role="alert">{{ english ? 'Delete this note?' : '确定删除这条备注？' }}</p>
      <div class="note-actions">
        <NButton v-if="note && !confirmDelete" type="error" quaternary :disabled="saving"
          class="note-remove" @click="confirmDelete = true">{{ english ? 'Delete' : '删除' }}</NButton>
        <NButton :disabled="saving" @click="confirmDelete ? confirmDelete = false : editing = false">
          {{ english ? 'Cancel' : '取消' }}
        </NButton>
        <NButton v-if="confirmDelete" class="confirm-remove" type="error" :loading="saving" @click="submit(true)">
          {{ english ? 'Confirm deletion' : '确认删除' }}
        </NButton>
        <NButton v-else type="primary" class="note-save" attr-type="submit" :loading="saving" :disabled="!valid">
          {{ english ? 'Save' : '保存' }} · Shift+Enter
        </NButton>
      </div>
    </form>
  </NModal>
</template>

<script setup lang="ts">
import { computed, ref, watch, onDeactivated } from 'vue'
import { NButton, NModal, NPopover } from 'naive-ui'

const props = defineProps<{
  name: string
  english: boolean
  note: string | null
  save: (next: string | null) => Promise<void>
}>()
const label = computed(() => (props.english ? (props.note ? 'Edit note' : 'Add note') : (props.note ? '编辑备注' : '添加备注')) + ' · ' + props.name)
const editing = ref(false)
const saving = ref(false)
const confirmDelete = ref(false)
const error = ref('')
const draft = ref('')
const editor = ref<HTMLTextAreaElement>()
const count = (text: string) => Array.from(text).length
const size = computed(() => count(draft.value))
const valid = computed(() => draft.value.trim().length > 0 && size.value <= 500 && draft.value !== props.note)
const phrases = computed(() => props.english ? ['Great teamwork', 'Plays frontline', 'Strong engage', 'Good peel']
  : ['配合默契', '擅长前排', '开团果断', '保护后排'])
const addition = (text: string) => (draft.value && !/\s$/.test(draft.value) ? ' · ' : '') + text
function append(text: string) {
  draft.value += addition(text)
  editor.value?.focus()
}
function open() {
  draft.value = props.note || ''
  error.value = ''
  confirmDelete.value = false
  editing.value = true
}
function shortcut(event: KeyboardEvent) {
  if (event.key === 'Enter' && event.shiftKey && !event.isComposing && !confirmDelete.value) {
    event.preventDefault()
    void submit(false)
  }
}
async function submit(remove: boolean) {
  if (saving.value || remove !== confirmDelete.value || (!remove && !valid.value)) return
  error.value = ''
  saving.value = true
  try {
    await props.save(remove ? null : draft.value)
    editing.value = false
  } catch {
    error.value = props.english ? 'Could not save. Refresh the player and try again.' : '未能保存，请刷新玩家资料后重试。'
  } finally {
    saving.value = false
  }
}
watch(editing, show => { if (!show) draft.value = '' })
onDeactivated(() => { editing.value = false })
</script>

<style scoped>
.note-button { cursor: pointer; color: var(--hk-action); background: var(--hk-tint); border: 0; border-radius: 4px;
  font: inherit; font-size: 11px; line-height: 16px; padding: 1px 5px; white-space: nowrap; }
.note-button.tagged { color: white; background: #49914d; }
.note-button.tagged:hover { background: #5aa15e; }
.note-button:focus-visible, .suggestions button:focus-visible { outline: 2px solid var(--hk-action); outline-offset: 2px; }
.note-preview { max-width: 268px; max-height: 210px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; }
.note-preview small, .note-hint { color: var(--hk-muted); font-size: 12px; }
.note-form { max-height: calc(100vh - 125px); overflow: auto; padding: 2px; color: var(--hk-ink); }
.note-input { width: 100%; box-sizing: border-box; resize: vertical; min-height: 80px; border-radius: 10px;
  border: 1px solid var(--hk-line); background: var(--hk-hover); color: inherit; padding: 10px; font: inherit; }
.note-input:focus { outline: 2px solid var(--hk-action); outline-offset: -2px; }
.note-hint, .note-actions, .suggestions { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; }
.note-hint { justify-content: space-between; margin: 5px 0 12px; }
.note-form p, .danger { color: var(--hk-loss); }
.suggestions button { border: 0; color: var(--hk-action); background: var(--hk-tint); border-radius: 8px;
  padding: 5px 8px; font-size: 12px; cursor: pointer; }
.suggestions button:disabled { opacity: .5; cursor: default; }
.note-actions { margin-top: 18px; justify-content: flex-end; }
.note-remove { margin-right: auto; }
</style>
