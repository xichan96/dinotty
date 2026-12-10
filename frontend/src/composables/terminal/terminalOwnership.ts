// PTY size ownership: which device's grid the PTY should follow, how a trusted
// gesture schedules a claim, and how the claim rides along with input so the
// server resizes before processing the keystroke. Extracted from useTerminal.
import { getActivePaneId } from './terminalFocus'
import { isTouchDevice } from '../../utils/terminalInput'
import { recordThrottled } from '../debug/useDebugRecorder'
import type { ClientMsg, SizeClaim } from '../../types/protocol'

export interface OwnershipHost {
  /** Send over WebSocket or transport; false when nothing accepted it. */
  send: (msg: ClientMsg) => boolean
  scheduleSettleResize: () => void
  /** True while a replay/sync transaction owns the output stream. */
  transactionBusy: () => boolean
  /** This device's native grid, or null while collapsed/unmeasurable. */
  claimDims: () => SizeClaim | null
  paneVisible: () => boolean
  isDestroyed: () => boolean
  sessionExited: () => boolean
  paneId: () => string
}

const CLAIM_DEDUP_MS = 2000

export class TerminalOwnership {
  isOwner = false
  claimNeeded = false
  claimQueued = false
  private claimTimer: ReturnType<typeof setTimeout> | null = null
  private claimCleanup: (() => void) | null = null
  private lastClaim: { cols: number; rows: number; at: number } | null = null
  private _knownCols = 0
  private _knownRows = 0

  constructor(private readonly host: OwnershipHost) {}

  get knownGrid(): { cols: number; rows: number } {
    return { cols: this._knownCols, rows: this._knownRows }
  }

  get knownCols(): number {
    return this._knownCols
  }

  set knownCols(value: number) {
    this._knownCols = value
  }

  get knownRows(): number {
    return this._knownRows
  }

  set knownRows(value: number) {
    this._knownRows = value
  }

  setKnownGrid(cols: number, rows: number) {
    this._knownCols = cols
    this._knownRows = rows
  }

  /** A peer claimed; this device no longer owns the PTY size. */
  adoptPeerGrid(cols: number, rows: number) {
    this.isOwner = false
    this._knownCols = cols
    this._knownRows = rows
  }

  /** Server accepted our resize: this device no longer owns this grid. */
  setPeerGrid(cols: number, rows: number) {
    this.isOwner = false
    this.claimNeeded = true
    this.claimQueued = false
    this._knownCols = cols
    this._knownRows = rows
  }

  /** Resolve ownership after the server's Reconnected frame. */
  setReconnected(owns: boolean, cols: number, rows: number) {
    this.isOwner = owns
    this.claimNeeded = !owns
    this.claimQueued = false
    this._knownCols = cols
    this._knownRows = rows
  }

  installTriggers(wrapper: HTMLElement) {
    const mark = (event: Event) => {
      if (!event.isTrusted) return
      this.markNeeded()
    }
    const onFocus = () => {
      if (typeof document !== 'undefined' && document.visibilityState === 'visible') {
        this.markNeeded()
      }
    }
    let resizeTimer: ReturnType<typeof setTimeout> | null = null
    const onResize = () => {
      if (typeof document === 'undefined') return
      if (document.visibilityState !== 'visible' || !document.hasFocus()) return
      // A user resize while this device is focused is a strong ownership
      // signal. Debounce the drag and skip when the native grid already
      // matches the PTY.
      if (resizeTimer) clearTimeout(resizeTimer)
      resizeTimer = setTimeout(() => {
        resizeTimer = null
        if (this.isOwner) return
        const dims = this.host.claimDims()
        if (!dims) return
        if (dims.cols === this._knownCols && dims.rows === this._knownRows) return
        this.markNeeded()
      }, 300)
    }
    wrapper.addEventListener('pointerdown', mark, true)
    wrapper.addEventListener('touchstart', mark, true)
    wrapper.addEventListener('keydown', mark, true)
    window.addEventListener('focus', onFocus)
    // Touch devices fire resize for address-bar churn; use gestures instead.
    if (!isTouchDevice()) window.addEventListener('resize', onResize)
    this.claimCleanup = () => {
      wrapper.removeEventListener('pointerdown', mark, true)
      wrapper.removeEventListener('touchstart', mark, true)
      wrapper.removeEventListener('keydown', mark, true)
      window.removeEventListener('focus', onFocus)
      if (!isTouchDevice()) window.removeEventListener('resize', onResize)
      if (resizeTimer) clearTimeout(resizeTimer)
    }
  }

  dispose() {
    this.claimCleanup?.()
    this.claimCleanup = null
    if (this.claimTimer) {
      clearTimeout(this.claimTimer)
      this.claimTimer = null
    }
  }

  /**
   * A trusted gesture happened. Give the input path ~200ms to carry the claim
   * on its input message; otherwise send a standalone claim so a tap or focus
   * still converges the PTY.
   */
  markNeeded() {
    if (this.host.isDestroyed() || this.host.sessionExited()) return
    if (this.isOwner) return
    if (!this.host.paneVisible()) return
    this.claimNeeded = true
    if (this.claimTimer) clearTimeout(this.claimTimer)
    this.claimTimer = setTimeout(() => {
      this.claimTimer = null
      this.maybeSend()
    }, 200)
  }

  /** True when this device should claim on attach (visible AND focused). */
  shouldClaimOnAttach(): boolean {
    if (typeof document === 'undefined') return false
    if (document.visibilityState !== 'visible' || !document.hasFocus()) return false
    return this.host.paneVisible() || getActivePaneId() === this.host.paneId()
  }

  /** Re-resolve on reconnect; a stale owner must not resize before Reconnected. */
  resetForConnect() {
    this.isOwner = false
    this.claimNeeded = false
    this.claimQueued = false
    this._knownCols = 0
    this._knownRows = 0
    this.lastClaim = null
    if (this.claimTimer) {
      clearTimeout(this.claimTimer)
      this.claimTimer = null
    }
  }

  /** Send only a claim that was explicitly queued (post-replay). */
  maybeSendQueued() {
    if (!this.claimQueued) return
    this.maybeSend()
  }

  maybeSend() {
    if (this.host.isDestroyed() || this.host.sessionExited()) return
    if (!this.claimNeeded) {
      this.claimQueued = false
      return
    }
    if (this.host.transactionBusy()) {
      this.claimQueued = true
      return
    }
    const dims = this.host.claimDims()
    if (!dims) return
    if (dims.cols === this._knownCols && dims.rows === this._knownRows) {
      this.claimNeeded = false
      this.claimQueued = false
      return
    }
    if (this.isDuplicate(dims)) {
      this.claimNeeded = false
      this.claimQueued = false
      return
    }
    recordThrottled('term.claim.send', { cols: dims.cols, rows: dims.rows }, 250)
    const sent = this.host.send({ type: 'claim', cols: dims.cols, rows: dims.rows })
    if (sent) this.takeOwnership(dims)
    else this.claimQueued = true
  }

  /** Claim to attach to the input message about to be sent, if any. */
  consumeForInput(): SizeClaim | undefined {
    if (!this.claimNeeded && !this.claimQueued) return undefined
    if (this.host.transactionBusy()) {
      this.claimQueued = true
      return undefined
    }
    const dims = this.host.claimDims()
    if (!dims) return undefined
    if (dims.cols === this._knownCols && dims.rows === this._knownRows) {
      this.claimNeeded = false
      this.claimQueued = false
      return undefined
    }
    if (this.isDuplicate(dims)) {
      this.claimNeeded = false
      this.claimQueued = false
      return undefined
    }
    recordThrottled('term.claim.input', { cols: dims.cols, rows: dims.rows }, 250)
    this.takeOwnership(dims)
    return dims
  }

  private takeOwnership(dims: SizeClaim) {
    this.isOwner = true
    this.claimNeeded = false
    this.claimQueued = false
    this._knownCols = dims.cols
    this._knownRows = dims.rows
    this.lastClaim = { cols: dims.cols, rows: dims.rows, at: Date.now() }
    if (this.claimTimer) {
      clearTimeout(this.claimTimer)
      this.claimTimer = null
    }
    this.host.scheduleSettleResize()
  }

  private isDuplicate(dims: SizeClaim): boolean {
    const last = this.lastClaim
    if (!last) return false
    if (last.cols !== dims.cols || last.rows !== dims.rows) return false
    return Date.now() - last.at < CLAIM_DEDUP_MS
  }
}
