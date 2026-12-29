<template>
  <div class="flex items-center gap-2">
    <NButton size="tiny" type="primary" :disabled="disabled || saving" @click="open">
      {{ t('settings.shortcutSelector.select') }}
    </NButton>
    <span>{{ shortcutId || t('settings.shortcutSelector.unset') }}</span>
    <NModal
      :show="show"
      :mask-closable="!saving"
      :close-on-esc="!saving"
      @update:show="(visible) => !visible && close()"
      @after-enter="capture?.focus()"
    >
      <NCard style="width: min(440px, calc(100vw - 32px))" role="dialog" aria-modal="true"
        :aria-label="english ? 'Game exit shortcut' : '结束游戏快捷键'"
        :title="english ? 'Game exit shortcut' : '结束游戏快捷键'">
        <p :id="instructionsId" class="mb-3">
          {{ english
            ? 'Use Ctrl, Alt, or Shift. F1–F11 need at least one modifier. Letters and numbers need at least two. The Windows key and Alt+F4 are unavailable.'
            : '使用 Ctrl、Alt 或 Shift。F1–F11 至少搭配一个修饰键，字母或数字至少搭配两个。Windows 键和 Alt+F4 不可用。' }}
        </p>
        <input
          ref="capture"
          :aria-label="english ? 'Shortcut keys' : '快捷键组合'"
          :aria-invalid="invalid"
          :aria-describedby="invalid ? instructionsId + ' ' + errorId : instructionsId"
          class="w-full rounded border border-gray-500 bg-transparent px-3 py-2"
          style="box-sizing: border-box"
          readonly
          :value="draft || ''"
          @keydown="record"
        />
        <p v-if="invalid" :id="errorId" role="alert" class="mt-2 text-sm" style="color: var(--hk-loss)">
          {{ english ? 'Invalid shortcut. Press a supported combination.' : '此组合不可用。请按上面的规则重新输入。' }}
        </p>
        <div class="mt-4 flex justify-end gap-2">
          <NButton size="small" :disabled="saving" @click="close">
            {{ english ? 'Cancel' : '取消' }}
          </NButton>
          <NButton size="small" :disabled="!shortcutId || saving" @click="clearShortcut">
            {{ english ? 'Clear' : '清除' }}
          </NButton>
          <NButton size="small" type="primary" :disabled="!draft || saving" :loading="saving" @click="saveDraft">
            {{ english ? 'Save' : '保存' }}
          </NButton>
        </div>
      </NCard>
    </NModal>
  </div>
</template>

<script setup lang="ts">
import { useTranslation } from 'i18next-vue'
import { NButton, NCard, NModal, useMessage } from 'naive-ui'
import { ref, useId, useTemplateRef } from 'vue'

const props = defineProps<{
  shortcutId: string | null
  disabled: boolean
  english: boolean
  save: (shortcut: string | null) => Promise<unknown>
}>()
const { t } = useTranslation()
const message = useMessage()
const capture = useTemplateRef<HTMLInputElement>('capture')
const instructionsId = useId()
const errorId = useId()
const show = ref(false)
const saving = ref(false)
const draft = ref<string | null>(null)
const invalid = ref(false)
const navigationKeys = new Set(['Tab', 'Escape', 'ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown',
  'Home', 'End', 'PageUp', 'PageDown'])
const modifierKeys = new Set(['Control', 'Alt', 'Shift', 'Meta', 'AltGraph'])

function open() {
  if (show.value || saving.value || props.disabled) return
  draft.value = props.shortcutId
  invalid.value = false
  show.value = true
}

function close() {
  if (!saving.value) show.value = false
}

function record(event: KeyboardEvent) {
  if (!show.value || saving.value || navigationKeys.has(event.key) || modifierKeys.has(event.key)) return
  const modifiers = [
    event.ctrlKey && 'Control',
    event.altKey && 'Alt',
    event.shiftKey && 'Shift'
  ].filter(Boolean)
  const alphanumeric = /^(?:Key|Digit)([A-Z0-9])$/.exec(event.code)?.[1]
  const functionKey = /^F(?:[1-9]|1[01])$/.test(event.code) ? event.code : null
  const key = modifiers.length >= 2 ? alphanumeric ?? functionKey : functionKey
  event.preventDefault()
  if (event.metaKey || !modifiers.length || !key || (modifiers.length === 1 && event.altKey && key === 'F4')) {
    draft.value = null
    invalid.value = true
    return
  }
  draft.value = [...modifiers, key].join('+')
  invalid.value = false
}

function saveDraft() {
  if (draft.value) return submit(draft.value)
}

function clearShortcut() {
  if (props.shortcutId) return submit(null)
}

async function submit(value: string | null) {
  if (!show.value || saving.value || props.disabled) return
  saving.value = true
  try {
    await props.save(value)
    show.value = false
  } catch (error) {
    const failure = error as { message?: string } | null
    message.error(failure?.message || (props.english ? 'Could not save the shortcut.' : '无法保存快捷键。'))
  } finally {
    saving.value = false
  }
}
</script>
