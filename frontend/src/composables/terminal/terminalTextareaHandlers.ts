import type { Terminal as XTerm } from '@xterm/xterm'
import { isTauri } from '../app/useTransport'
import { settings } from '../settings/useSettings'
import {
  hasTouchHardware,
  isShiftSymbolChar,
  isTouchDevice,
  stripImeConfirmSpace,
} from '../../utils/terminalInput'
import { configureMobileInputTextarea } from './terminalFocus'
import type { TerminalIme229 } from './terminalIme229'

/**
 * Callbacks the textarea wiring needs from its owning TerminalInstance.
 * Everything is a thunk so the lazily-built collaborators are resolved on
 * demand, matching how the instance itself accesses them.
 */
export interface TerminalTextareaHandlerDeps {
  ime: () => TerminalIme229
  xterm: () => XTerm | null
  isComposing: () => boolean
  setComposing: (value: boolean) => void
  sendData: (data: string) => void
  resolveSym: (data: string, src: 0 | 1, now: number) => boolean
  emitInput: (data: string) => boolean
  clearSymCredits: () => void
}

/**
 * Wires xterm's helper textarea for composition, macOS text replacement,
 * iPadOS dictation/autocorrect and IME-confirm handling.
 * Returns a cleanup function that fully detaches the listeners.
 */
export function installTerminalTextareaHandlers(
  textarea: HTMLTextAreaElement,
  deps: TerminalTextareaHandlerDeps
): () => void {
  if (isTouchDevice()) configureMobileInputTextarea(textarea)

  // Track IME composition state on all platforms so focusActive() can
  // defer .focus()/.blur()/.fit() during composition. Interrupting an
  // in-flight composition causes xterm's diff-fallback to leak preedit
  // text as raw input (P3).
  const onCompositionStart = () => {
    deps.ime().clear()
    deps.setComposing(true)
    textarea.dataset.dinottyComposing = 'true'
  }
  const onCompositionEnd = () => {
    deps.setComposing(false)
    textarea.dataset.dinottyComposing = 'false'
  }
  textarea.addEventListener('compositionstart', onCompositionStart)
  textarea.addEventListener('compositionend', onCompositionEnd)

  // FIX: intercept macOS input method text replacement (e.g. Raycast snippets).
  // xterm.js accumulates typed chars in the textarea. When a snippet expands,
  // the OS replaces the trigger text via insertText:replacementRange:. We track
  // the textarea value via `input` events, then on `beforeinput` send backspaces
  // for the old value before xterm.js forwards the new text to the PTY.
  let _trackedTextareaValue = ''
  textarea.addEventListener('input', ((e: Event) => {
    const ie = e as InputEvent
    const ime = deps.ime()
    const tailReplacement = ime.tailReplacement
    if (tailReplacement) {
      const matches =
        !ie.isComposing &&
        ie.inputType === 'insertText' &&
        ie.data === tailReplacement.data &&
        textarea.value === tailReplacement.value
      ime.tailReplacement = null
      if (tailReplacement.sawRaw && matches) {
        ime.inputData = ie.data
        ime.armFallback()
        return
      }
      if (tailReplacement.sawRaw) {
        // The DOM is the authoritative result. Reconcile from the original
        // chain baseline so a later prediction mismatch cannot discard the
        // earlier raw candidates that were already suppressed.
        ime.inputData = ie.data
        ime.flush(true)
        return
      }
      ime.clear()
    }
    if (ime.baselineActive && !ie.isComposing) {
      ime.inputData = ie.data
      ime.armFallback()
      return
    }
    if (ie.isComposing) return
    _trackedTextareaValue = textarea.value
  }) as EventListener)
  textarea.addEventListener('beforeinput', ((e: Event) => {
    const ie = e as InputEvent
    const ime = deps.ime()
    // iOS dictation revises its current hypothesis by selecting a textarea
    // tail and emitting the whole replacement as insertText. xterm treats
    // that data as a fresh append, so arm our existing snapshot/diff path
    // before xterm's input listener sees it. All unmatched events continue
    // through the existing replacement-text handling below.
    if (
      hasTouchHardware() &&
      !isTauri() &&
      settings.mobile_input_mode === 'system' &&
      !deps.isComposing() &&
      !ie.isComposing &&
      !deps.xterm()?.options.screenReaderMode &&
      ie.inputType === 'insertText' &&
      typeof ie.data === 'string' &&
      ie.data
    ) {
      const start = textarea.selectionStart
      const end = textarea.selectionEnd
      if (
        start != null &&
        end != null &&
        start !== end &&
        end === textarea.value.length &&
        ime.owner !== 'key'
      ) {
        if (!ime.baselineActive) ime.start('tail-replacement')
        if (ime.owner === 'tail-replacement') {
          ime.tailReplacement = {
            data: ie.data,
            value: `${textarea.value.slice(0, start)}${ie.data}`,
            sawRaw: false,
          }
          return
        }
      }
    }
    if (deps.isComposing()) return
    if (ie.inputType !== 'insertReplacementText') return
    // iPadOS autocapitalisation and autocorrect also arrive as
    // insertReplacementText. The snippet workaround below cannot help there:
    // it deletes the whole accumulated textarea (one backspace per character
    // ever typed) because xterm never clears that helper. Arm the snapshot
    // instead and let the DOM diff turn the replacement into the minimal
    // edit, so a casing fix cannot take a bite out of the line.
    if (hasTouchHardware() && !isTauri()) {
      if (ime.owner == null) ime.start('key')
      return
    }
    // Only intercept insertReplacementText (macOS text replacement);
    // insertText is normal typing and must not send backspaces.
    const ranges = typeof ie.getTargetRanges === 'function' ? ie.getTargetRanges() : []
    const rangeLen =
      ranges.length > 0
        ? (ranges[0] as StaticRange).endOffset - (ranges[0] as StaticRange).startOffset
        : 0
    const deleteLen = Math.max(rangeLen, _trackedTextareaValue.length)
    if (deleteLen > 0) {
      deps.sendData('\x7f'.repeat(deleteLen))
      _trackedTextareaValue = ''
    }
  }) as EventListener)

  let onImeInput: ((e: InputEvent) => void) | null = null
  if (isTauri() || isTouchDevice()) {
    onImeInput = (e: InputEvent) => {
      const ime = deps.ime()
      if (ime.baselineActive) return
      if (e.inputType !== 'insertText') return
      const data = stripImeConfirmSpace(e.data || '')
      if (!isShiftSymbolChar(data)) return
      if (deps.resolveSym(data, 0, performance.now())) deps.emitInput(data)
    }
    textarea.addEventListener('input', onImeInput as EventListener)
  }

  return () => {
    if (onImeInput) {
      // Mirrors the original chained cleanup: drop the extra IME listener and
      // clear its symbol credits before tearing down the composition listeners.
      textarea.removeEventListener('input', onImeInput as EventListener)
      deps.clearSymCredits()
    }
    textarea.removeEventListener('compositionstart', onCompositionStart)
    textarea.removeEventListener('compositionend', onCompositionEnd)
    delete textarea.dataset.dinottyComposing
    deps.setComposing(false)
  }
}
