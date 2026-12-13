// Terminal input pipeline: xterm onData handling (IME rescue, WKWebView
// replay dedup, shift-symbol pairing), mobile modifier application, and the
// send path that carries a size claim on the same message. Extracted from
// useTerminal; the host supplies IME/wheel state, claim consumption and the
// transport send.
import type { ClientMsg, SizeClaim } from '../../types/protocol'
import { isTauri } from '../app/useTransport'
import { getActivePaneId } from './terminalFocus'
import { recordImeInput } from '../../utils/imeDiagnostics'
import {
  IME_SYM_PAIR_MS,
  applyMobileTerminalModifiers,
  emptyMobileTerminalModifiers,
  isDuplicateOnData,
  isShiftSymbolChar,
  isTouchDevice,
  mobileTerminalModifierActive,
  stripImeConfirmSpace,
  type MobileTerminalModifiers,
} from '../../utils/terminalInput'
import type { Ime229Owner, TailReplacement } from './terminalIme229'

export interface ImeState {
  baselineActive: boolean
  owner: Ime229Owner | null
  tailReplacement: TailReplacement | null
}

export interface InputHost {
  imeState: () => ImeState
  wheelBypassActive: () => boolean
  sessionExited: () => boolean
  paneId: () => string
  /** Send a client message; false when nothing accepted it. */
  sendMsg: (msg: ClientMsg) => void | Promise<void>
  consumeClaim: () => SizeClaim | undefined
  onInput: (data: string) => void
}

interface SymCredit {
  data: string
  src: 0 | 1
  at: number
}

export class TerminalInput {
  private lastInputData = ''
  private lastInputTime = 0
  private symCredits: SymCredit[] = []
  private modifiers: MobileTerminalModifiers = emptyMobileTerminalModifiers()

  constructor(private readonly host: InputHost) {}

  sendData(data: string, force = false): void | Promise<void> {
    if (this.host.sessionExited()) return
    // Only the active pane sends input (WKWebView multi-focus duplication).
    if (!force && getActivePaneId() !== null && getActivePaneId() !== this.host.paneId()) {
      return
    }
    const claim = force ? undefined : this.host.consumeClaim()
    const msg: ClientMsg = claim ? { type: 'input', data, claim } : { type: 'input', data }
    return this.host.sendMsg(msg)
  }

  emitInput(data: string): boolean {
    if (this.host.sessionExited()) return false
    if (getActivePaneId() !== null && getActivePaneId() !== this.host.paneId()) return false
    recordImeInput('emit', data)
    this.host.onInput(data)
    this.sendData(data)
    return true
  }

  resolveSym(data: string, src: 0 | 1, now: number): boolean {
    if (this.symCredits.length) {
      this.symCredits = this.symCredits.filter((c) => now - c.at < IME_SYM_PAIR_MS)
    }
    const i = this.symCredits.findIndex((c) => c.data === data && c.src !== src)
    if (i >= 0) {
      this.symCredits.splice(i, 1)
      return false
    }
    this.symCredits.push({ data, src, at: now })
    return true
  }

  handleXtermData(rawData: string, fromIme229 = false) {
    recordImeInput(fromIme229 ? 'ime229' : 'onData', rawData)
    // Mouse reports from our synthetic wheel dispatches are legitimate repeats.
    if (this.host.wheelBypassActive()) {
      this.emitInput(rawData)
      return
    }
    const ime = this.host.imeState()
    if (
      !fromIme229 &&
      ime.owner === 'tail-replacement' &&
      ime.tailReplacement &&
      rawData === ime.tailReplacement.data
    ) {
      ime.tailReplacement.sawRaw = true
      return
    }
    // The 229 cycle owns the final textarea diff; onData would duplicate it.
    if (ime.baselineActive) return
    const tauri = isTauri()
    const rescueImeSymbols = tauri || isTouchDevice()
    let data = rescueImeSymbols ? stripImeConfirmSpace(rawData) : rawData
    if (!data) return
    const now = performance.now()
    // Gate the WKWebView replay dedup to Tauri: on web the 2ms window only
    // corrupts legitimate fast repeats.
    if (tauri && isDuplicateOnData(data, this.lastInputData, this.lastInputTime, now)) return
    this.lastInputData = data
    this.lastInputTime = now
    if (rescueImeSymbols && isShiftSymbolChar(data)) {
      if (!this.resolveSym(data, 1, now)) return
    }
    if (fromIme229 && (data.includes('\x1b') || data.includes('\x7f'))) {
      this.emitInput(data)
      return
    }
    const modified = applyMobileTerminalModifiers(data, this.modifiers)
    data = modified.data
    this.modifiers = modified.modifiers
    if (modified.consumed && typeof window !== 'undefined') {
      window.dispatchEvent(
        new CustomEvent('dinotty-mobile-modifiers-consumed', {
          detail: { paneId: this.host.paneId(), modifiers: { ...this.modifiers } },
        })
      )
    }
    this.emitInput(data)
  }

  clearSymCredits() {
    this.symCredits = []
  }

  setVirtualModifiers(modifiers: MobileTerminalModifiers) {
    this.modifiers = { ...modifiers }
  }

  clearVirtualModifiers(notify = true) {
    const hadModifiers = Object.values(this.modifiers).some(mobileTerminalModifierActive)
    this.modifiers = emptyMobileTerminalModifiers()
    if (notify && hadModifiers && typeof window !== 'undefined') {
      window.dispatchEvent(
        new CustomEvent('dinotty-mobile-modifiers-consumed', {
          detail: { paneId: this.host.paneId(), modifiers: { ...this.modifiers } },
        })
      )
    }
  }
}
