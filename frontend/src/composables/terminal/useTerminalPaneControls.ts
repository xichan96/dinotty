// TerminalPane's public control surface: focus/blur/fit, input and modifier
// forwarding, paste, search toggle and font adjustment. Thin over TerminalInstance.
import { ref, type Ref } from 'vue'
import type { TerminalInstance } from './useTerminal'
import type { MobileTerminalModifiers } from '../../utils/terminalInput'

export interface PaneControlsDeps {
  getTerminal: () => TerminalInstance | null
  paneAlive: Ref<boolean>
  searchVisible: Ref<boolean>
  scrollPos: Ref<{ kick: () => void } | null>
}

export function useTerminalPaneControls(deps: PaneControlsDeps) {
  const pendingFocus = ref(false)

  function focus() {
    const terminal = deps.getTerminal()
    if (terminal?.xterm) {
      pendingFocus.value = false
      terminal.focus()
      return
    }
    pendingFocus.value = true
  }

  function blur() {
    pendingFocus.value = false
    deps.getTerminal()?.blur()
  }

  function fit() {
    deps.getTerminal()?.fit()
  }

  function isComposing(): boolean {
    return deps.getTerminal()?.isComposing ?? false
  }

  function sendData(data: string, force?: boolean) {
    return deps.getTerminal()?.sendData(data, force)
  }

  function setVirtualModifiers(modifiers: MobileTerminalModifiers) {
    deps.getTerminal()?.setVirtualModifiers(modifiers)
  }

  function pasteFromClipboard(text: string, autoEnter = false, focusTerminal = true): boolean {
    const terminal = deps.getTerminal()
    if (!deps.paneAlive.value || !terminal || !text) return false
    if (focusTerminal) terminal.focus()
    terminal.pasteText(text)
    if (autoEnter && !/[\r\n]/.test(text)) terminal.sendInput('\r')
    return true
  }

  function setOutputListener(cb: ((data: string) => void) | null) {
    const terminal = deps.getTerminal()
    if (terminal) terminal.onRawOutput = cb
  }

  function toggleSearch() {
    deps.searchVisible.value = !deps.searchVisible.value
  }

  function scrollToBottom() {
    deps.getTerminal()?.xterm?.scrollToBottom()
    deps.scrollPos.value?.kick()
  }

  function adjustFontSize(delta: number) {
    deps.getTerminal()?.adjustFontSize(delta)
  }

  function resetFontSize() {
    deps.getTerminal()?.resetFontSize()
  }

  return {
    pendingFocus,
    focus,
    blur,
    fit,
    isComposing,
    sendData,
    setVirtualModifiers,
    pasteFromClipboard,
    setOutputListener,
    toggleSearch,
    scrollToBottom,
    adjustFontSize,
    resetFontSize,
  }
}
