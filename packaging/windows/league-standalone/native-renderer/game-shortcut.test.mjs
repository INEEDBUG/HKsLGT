import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { stripTypeScriptTypes } from 'node:module'
import test from 'node:test'

const source = readFileSync(new URL('./NativeGameShortcut.vue', import.meta.url), 'utf8')
const script = stripTypeScriptTypes(source.slice(source.indexOf('const props'), source.indexOf('</script>')))

function mount(shortcutId = 'Control+F2') {
  const calls = []
  const errors = []
  const props = {
    shortcutId,
    disabled: false,
    english: true,
    save(shortcut) {
      const request = Promise.withResolvers()
      calls.push({ shortcut, ...request })
      return request.promise
    }
  }
  const bindings = {
    defineProps: () => props,
    ref: value => ({ value }),
    useTemplateRef: () => ({ value: null }),
    useId: () => 'shortcut-test-id',
    useTranslation: () => ({ t: key => key }),
    useMessage: () => ({ error: message => errors.push(message) })
  }
  const setup = new Function(...Object.keys(bindings), script +
    '\nreturn { show, saving, draft, invalid, open, close, record, saveDraft, clearShortcut }')
  return { ...setup(...Object.values(bindings)), calls, errors }
}

function press(view, code, key, modifiers = {}) {
  let prevented = false
  view.record({
    code, key, ...modifiers,
    preventDefault() { prevented = true }
  })
  return prevented
}

test('unsupported chords clear the previous draft, block saving and allow correction', async () => {
  const view = mount()
  view.open()

  for (const [code, key, modifiers] of [
    ['F12', 'F12', { ctrlKey: true }],
    ['F4', 'F4', { altKey: true }],
    ['KeyQ', 'q', { ctrlKey: true }],
    ['Digit3', '3', { shiftKey: true }],
    ['F1', 'F1', {}],
    ['KeyQ', 'q', { ctrlKey: true, shiftKey: true, metaKey: true }]
  ]) {
    assert.equal(press(view, 'F11', 'F11', { shiftKey: true }), true)
    assert.equal(view.draft.value, 'Shift+F11')

    const prevented = press(view, code, key, modifiers)
    assert.equal(view.draft.value, null)
    assert.equal(prevented, true)
    assert.equal(view.invalid.value, true)
    await view.saveDraft()
    assert.equal(view.calls.length, 0)
  }

  assert.equal(press(view, 'Digit3', '3', { ctrlKey: true, shiftKey: true }), true)
  assert.equal(view.invalid.value, false)
  const save = view.saveDraft()
  assert.equal(view.calls[0].shortcut, 'Control+Shift+3')
  view.calls[0].resolve()
  await save
  assert.equal(view.show.value, false)
})

test('navigation and standalone modifier events leave the draft and their default behavior intact', () => {
  const view = mount()
  view.open()
  for (const [code, key, modifiers] of [
    ['Tab', 'Tab', { shiftKey: true }],
    ['Escape', 'Escape', {}],
    ['ArrowLeft', 'ArrowLeft', {}],
    ['Home', 'Home', { ctrlKey: true }],
    ['ControlLeft', 'Control', { ctrlKey: true }],
    ['AltLeft', 'Alt', { altKey: true }],
    ['ShiftLeft', 'Shift', { shiftKey: true }],
    ['MetaLeft', 'Meta', { metaKey: true }]
  ]) {
    assert.equal(press(view, code, key, modifiers), false)
    assert.equal(view.draft.value, 'Control+F2')
  }
})

test('cancel discards edits and reopening starts with the saved shortcut and no error', () => {
  const view = mount()
  view.open()
  press(view, 'F12', 'F12', { altKey: true })
  assert.equal(view.invalid.value, true)

  view.close()
  assert.equal(view.show.value, false)
  assert.equal(view.calls.length, 0)
  view.open()
  assert.equal(view.show.value, true)
  assert.equal(view.draft.value, 'Control+F2')
  assert.equal(view.invalid.value, false)
})

test('an in-flight save prevents duplicate actions, editing and closing', async () => {
  const view = mount()
  view.open()
  press(view, 'F4', 'F4', { ctrlKey: true, altKey: true })
  const save = view.saveDraft()
  assert.equal(view.saving.value, true)

  await view.saveDraft()
  await view.clearShortcut()
  view.close()
  view.open()
  press(view, 'F12', 'F12', { ctrlKey: true })
  assert.equal(view.show.value, true)
  assert.equal(view.draft.value, 'Control+Alt+F4')
  assert.equal(view.calls.length, 1)

  view.calls[0].resolve()
  await save
  assert.equal(view.show.value, false)
  assert.equal(view.saving.value, false)
})

test('native save failure leaves the editor open and a corrected shortcut can be saved', async () => {
  const view = mount()
  view.open()
  const first = view.saveDraft()
  view.calls[0].reject(new Error('Shortcut is already in use.'))
  await first
  assert.deepEqual(view.errors, ['Shortcut is already in use.'])
  assert.equal(view.show.value, true)
  assert.equal(view.saving.value, false)

  press(view, 'F1', 'F1', { ctrlKey: true })
  const corrected = view.saveDraft()
  assert.equal(view.calls[1].shortcut, 'Control+F1')
  view.calls[1].resolve()
  await corrected
  assert.equal(view.show.value, false)
})

test('clear removes the saved shortcut even after an invalid draft and is a no-op when unset', async () => {
  const view = mount()
  view.open()
  press(view, 'F12', 'F12', { ctrlKey: true })
  const clear = view.clearShortcut()
  assert.equal(view.calls[0].shortcut, null)
  view.calls[0].resolve()
  await clear
  assert.equal(view.show.value, false)

  const unset = mount(null)
  unset.open()
  void unset.clearShortcut()
  assert.equal(unset.calls.length, 0)
})

test('the template links invalid input to an alert and guards all modal close paths while saving', () => {
  assert.match(source, /:aria-invalid="invalid"/)
  assert.match(source, /:aria-describedby=.*errorId/)
  assert.match(source, /v-if="invalid"[^>]*role="alert"/)
  assert.match(source, /:mask-closable="!saving"/)
  assert.match(source, /:close-on-esc="!saving"/)
  assert.match(source, /@update:show="\(visible\) => !visible && close\(\)"/)
  assert.match(source, /@click="close"[^>]*>\s*\{\{ english \? 'Cancel' : '取消'/)
  assert.match(source, /:disabled="!draft \|\| saving"/)
})
