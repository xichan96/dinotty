import { describe, expect, it, vi } from 'vitest'
import { nextTick, ref } from 'vue'
import { useMobileKeyboardCommands } from '../components/keyboard/useMobileKeyboardCommands'

/**
 * Characterization of the mobile keyboard's suggestion / history / textarea
 * commands: suggestion rows send straight to the terminal (killing the current
 * line first), while the caret tools only edit the local textarea.
 */

function setup(opts: { kbMode?: 'default' | 'action'; text?: string } = {}) {
  const send = vi.fn(async (_target: 'active', _data: string) => {})
  const input = document.createElement('textarea')
  input.value = opts.text ?? ''
  input.setSelectionRange(input.value.length, input.value.length)
  const state = {
    kbMode: ref<'default' | 'action'>(opts.kbMode ?? 'action'),
    inputBuffer: ref(''),
    textInput: ref(opts.text ?? ''),
    textInputRef: ref<HTMLTextAreaElement | undefined>(input),
    resizeTextInput: vi.fn(),
    showHistoryPanel: ref(false),
    showFilePicker: ref(false),
    allSuggestions: ref<{ command: string }[]>([]),
    fetchSuggestions: vi.fn(async () => [{ command: 'git status' }]),
  }
  const commands = useMobileKeyboardCommands({
    send: (target, data) => send(target, data),
    hasActivePane: () => true,
    kbMode: state.kbMode,
    inputBuffer: state.inputBuffer,
    textInput: state.textInput,
    textInputRef: state.textInputRef,
    resizeTextInput: state.resizeTextInput,
    showHistoryPanel: state.showHistoryPanel,
    showFilePicker: state.showFilePicker,
    allSuggestions: state.allSuggestions as any,
    fetchSuggestions: state.fetchSuggestions as any,
  })
  return { commands, send, input, ...state }
}

describe('useMobileKeyboardCommands', () => {
  it('kills the current line before sending a selected suggestion', () => {
    const s = setup()
    s.inputBuffer.value = 'git sta'
    s.commands.onSuggestionSelect('git status')
    expect(s.send.mock.calls).toEqual([
      ['active', '\x15'],
      ['active', 'git status'],
    ])
    expect(s.inputBuffer.value).toBe('git status')
  })

  it('does not send the kill line when the buffer is empty', () => {
    const s = setup()
    s.commands.onSuggestionSelect('ls')
    expect(s.send.mock.calls).toEqual([['active', 'ls']])
  })

  it('edits the textarea without sending in action mode', () => {
    const s = setup({ kbMode: 'action' })
    s.commands.onSuggestionEdit('git status')
    expect(s.send).not.toHaveBeenCalled()
    expect(s.textInput.value).toBe('git status')
    expect(s.inputBuffer.value).toBe('git status')
  })

  it('sends an edited suggestion straight away in default mode', () => {
    const s = setup({ kbMode: 'default' })
    s.inputBuffer.value = 'git sta'
    s.commands.onSuggestionEdit('git status')
    expect(s.send.mock.calls).toEqual([
      ['active', '\x15'],
      ['active', 'git status'],
    ])
  })

  it('expands history and applies a selected entry', async () => {
    const s = setup()
    s.inputBuffer.value = 'old'
    await s.commands.onExpandHistory()
    expect(s.fetchSuggestions).toHaveBeenCalledWith(undefined, 100)
    expect(s.allSuggestions.value).toEqual([{ command: 'git status' }])
    expect(s.showHistoryPanel.value).toBe(true)

    s.commands.onHistoryPanelSelect('git status')
    expect(s.showHistoryPanel.value).toBe(false)
    expect(s.send.mock.calls).toEqual([
      ['active', '\x15'],
      ['active', 'git status'],
    ])
  })

  it('removes a deleted history entry locally', () => {
    const s = setup()
    s.allSuggestions.value = [{ command: 'a' }, { command: 'b' }]
    s.commands.onHistoryPanelDelete('a')
    expect(s.allSuggestions.value).toEqual([{ command: 'b' }])
  })

  it('replaces the selected textarea range and moves the caret', async () => {
    const s = setup({ text: 'hello world' })
    s.commands.replaceTextInputRange(6, 11, 'there')
    await nextTick()
    expect(s.textInput.value).toBe('hello there')
    expect(s.input.selectionStart).toBe(11)
    expect(s.input.selectionEnd).toBe(11)
  })

  it('inserts an escaped path at the caret and closes the picker', () => {
    const s = setup({ text: 'cd ' })
    s.showFilePicker.value = true
    s.commands.onFilePickerSelect('/work/a b')
    expect(s.textInput.value).toBe("cd '/work/a b'")
    expect(s.showFilePicker.value).toBe(false)
  })

  it('deletes the logical line under a caret with no selection', () => {
    const s = setup({ text: 'echo one\necho two' })
    s.input.setSelectionRange(17, 17)
    s.commands.deleteSelectedOrLogicalLine()
    expect(s.textInput.value).toBe('echo one\n')
  })
})
