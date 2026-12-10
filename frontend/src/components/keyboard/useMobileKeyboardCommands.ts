import { nextTick, type Ref } from 'vue'
import type { SuggestionItem } from '@/composables/keyboard/useHistory'
import { shellEscapePath, textDeletionRange } from '@/utils/shell'

/**
 * Suggestion / history / textarea-range commands for the mobile keyboard.
 *
 * These handlers translate toolbar and panel events into terminal sends or
 * textarea edits. Keeping them together makes the send-vs-edit split explicit:
 * suggestion rows send text straight to the terminal, while caret tools edit
 * the local textarea and only send on Enter.
 */
export function useMobileKeyboardCommands(opts: {
  send: (target: 'active', data: string) => Promise<void>
  hasActivePane: () => boolean
  kbMode: Ref<'default' | 'action'>
  inputBuffer: Ref<string>
  textInput: Ref<string>
  textInputRef: Ref<HTMLTextAreaElement | undefined>
  resizeTextInput: () => void
  showHistoryPanel: Ref<boolean>
  showFilePicker: Ref<boolean>
  allSuggestions: Ref<SuggestionItem[]>
  fetchSuggestions: (prefix?: string, limit?: number) => Promise<SuggestionItem[]>
}) {
  const {
    send,
    hasActivePane,
    kbMode,
    inputBuffer,
    textInput,
    textInputRef,
    resizeTextInput,
    showHistoryPanel,
    showFilePicker,
    allSuggestions,
  } = opts

  function onSuggestionSelect(command: string) {
    if (!hasActivePane()) return
    // Clear current input line before inserting suggestion
    const currentLen = inputBuffer.value.length
    if (currentLen > 0) {
      void send('active', '\x15') // Ctrl+U: kill line (works in bash/zsh)
    }
    inputBuffer.value = command
    void send('active', command)
  }

  function onSuggestionEdit(command: string) {
    if (kbMode.value === 'action') {
      inputBuffer.value = command
      textInput.value = command
      nextTick(() => {
        textInputRef.value?.focus()
        nextTick(resizeTextInput)
      })
    } else {
      if (hasActivePane() && inputBuffer.value.length > 0) {
        void send('active', '\x15')
      }
      inputBuffer.value = command
      if (hasActivePane()) void send('active', command)
    }
  }

  async function onExpandHistory() {
    try {
      allSuggestions.value = await opts.fetchSuggestions(undefined, 100)
    } catch {}
    showHistoryPanel.value = true
  }

  function onHistoryPanelSelect(command: string) {
    showHistoryPanel.value = false
    if (hasActivePane() && inputBuffer.value.length > 0) {
      void send('active', '\x15')
    }
    inputBuffer.value = command
    if (hasActivePane()) void send('active', command)
  }

  function onHistoryPanelDelete(command: string) {
    allSuggestions.value = allSuggestions.value.filter((s) => s.command !== command)
  }

  function replaceTextInputRange(start: number, end: number, replacement: string) {
    const el = textInputRef.value
    const caret = start + replacement.length
    textInput.value = textInput.value.slice(0, start) + replacement + textInput.value.slice(end)
    if (el) {
      nextTick(() => {
        el.selectionStart = el.selectionEnd = caret
        el.focus()
        nextTick(resizeTextInput)
      })
    } else {
      nextTick(resizeTextInput)
    }
  }

  function insertTextAtCaret(text: string) {
    const el = textInputRef.value
    const start = el?.selectionStart ?? textInput.value.length
    const end = el?.selectionEnd ?? start
    replaceTextInputRange(start, end, text)
  }

  function onFilePickerSelect(path: string) {
    insertTextAtCaret(shellEscapePath(path))
    showFilePicker.value = false
  }

  function deleteSelectedOrLogicalLine() {
    const value = textInput.value
    const el = textInputRef.value
    const start = el?.selectionStart ?? value.length
    const end = el?.selectionEnd ?? start
    const range = textDeletionRange(value, start, end)
    // Visual-line delete was considered and deferred; this toolbar uses logical lines.
    if (range.start !== range.end) replaceTextInputRange(range.start, range.end, '')
  }

  return {
    onSuggestionSelect,
    onSuggestionEdit,
    onExpandHistory,
    onHistoryPanelSelect,
    onHistoryPanelDelete,
    replaceTextInputRange,
    insertTextAtCaret,
    onFilePickerSelect,
    deleteSelectedOrLogicalLine,
  }
}
