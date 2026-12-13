// xterm custom key handling: IME 229 ownership, web-native paste passthrough,
// Ctrl+Shift+C/V, Windows copy and virtual-Meta copy/paste, and the shared
// shortcut handler. Extracted from useTerminal.attach.
import type { Terminal as XTerm } from '@xterm/xterm'
import { settings } from '../settings/useSettings'
import { isTauri } from '../app/useTransport'
import { useKeybindings } from '../settings/useKeybindings'
import { hasTouchHardware, handleTerminalShortcutKeydown } from '../../utils/terminalInput'
import { copyToClipboard, readClipboardText } from '../../utils/clipboard'
import { isWindowsClient } from '../../utils/clientPlatform'
import type { TerminalIme229 } from './terminalIme229'

export interface KeyboardHost {
  ime229: () => TerminalIme229
  isComposing: () => boolean
  xterm: () => XTerm | null
  sendData: (data: string, force?: boolean) => void | Promise<void>
}

export function installTerminalKeyHandler(xt: XTerm, host: KeyboardHost) {
  const pasteFromClipboard = () => {
    void readClipboardText().then((text) => {
      if (text) host.xterm()?.paste(text)
    })
  }
  const { isAppShortcut } = useKeybindings()

  return (e: KeyboardEvent): boolean => {
    // maxTouchPoints, not isTouchDevice(): desktop Safari/WKWebView exposes
    // `ontouchstart` without touch hardware, and arming the 229 machinery there
    // eats desktop IME commits (#256 regression).
    const acceptsTextarea229 =
      hasTouchHardware() && (settings.mobile_input_mode === 'system' || isTauri())
    const isTextarea229 =
      acceptsTextarea229 &&
      !e.isComposing &&
      !host.isComposing() &&
      (e.keyCode === 229 || e.key === 'Process')
    const ime = host.ime229()
    const ownsTextarea229 =
      isTextarea229 ||
      (acceptsTextarea229 && ime.owner === 'key' && ime.baselineActive && e.type === 'keyup')
    if (ownsTextarea229) {
      if (e.type === 'keydown' && !host.isComposing()) ime.start()
      else if (e.type === 'keyup') ime.flush(false)
      return false
    }
    if (e.type === 'keydown' && ime.baselineActive) ime.flush(true)
    if (e.type === 'keydown') {
      if (e.isComposing || (e as any).keyCode === 229 || e.key === 'Process') return true

      // Web only: let the OS-native Ctrl+V fire so the capture-phase paste
      // listener (setupTerminalDrop) receives clipboardData files/images.
      if (!isTauri() && e.ctrlKey && !e.shiftKey && !e.altKey && !e.metaKey && e.code === 'KeyV') {
        return false
      }

      if (e.ctrlKey && e.shiftKey) {
        if (e.key === 'C' && xt.hasSelection()) {
          void copyToClipboard(xt.getSelection()).catch(() => {})
          e.preventDefault()
          return false
        }
        if (e.key === 'V') {
          pasteFromClipboard()
          e.preventDefault()
          return false
        }
      }

      // Windows: Ctrl+C with a selection copies; otherwise SIGINT falls through.
      if (
        isWindowsClient &&
        e.ctrlKey &&
        !e.shiftKey &&
        !e.altKey &&
        !e.metaKey &&
        e.code === 'KeyC' &&
        xt.hasSelection()
      ) {
        void copyToClipboard(xt.getSelection()).catch(() => {})
        e.preventDefault()
        return false
      }

      const virtualMeta = settings.windowsAltAsCmd && isWindowsClient && e.altKey && !e.ctrlKey
      if (virtualMeta && !e.shiftKey) {
        if (e.code === 'KeyC' && xt.hasSelection()) {
          void copyToClipboard(xt.getSelection()).catch(() => {})
          e.preventDefault()
          e.stopPropagation()
          return false
        }
        if (e.code === 'KeyV') {
          pasteFromClipboard()
          e.preventDefault()
          e.stopPropagation()
          return false
        }
      }

      if (
        handleTerminalShortcutKeydown(
          e,
          (data) => host.sendData(data),
          virtualMeta,
          () => {
            const term = host.xterm()
            if (!term) return null
            const buf = term.buffer.active
            const line = buf.getLine(buf.cursorY)
            if (!line) return null
            return line.translateToString(true).slice(0, buf.cursorX)
          }
        )
      )
        return false

      if (virtualMeta && isAppShortcut(e)) return false
    }
    return true
  }
}
