// Grid fitting and resize scheduling: local fit, owner-grid adoption, the
// settle ladder, zero-size recovery and the peer-follow window. Extracted from
// useTerminal; the host supplies xterm/fitAddon/wrapper, ownership and
// transaction state, the wire resize send, and viewport pinning.
import type { FitAddon } from '@xterm/addon-fit'
import type { Terminal as XTerm } from '@xterm/xterm'
import type { TerminalOwnership } from './terminalOwnership'
import type { TerminalTransactions } from './terminalTransactions'
import type { TerminalWritePump } from './terminalWritePump'
import { recordThrottled } from '../debug/useDebugRecorder'

export interface TerminalFit {
  cols: number
  rows: number
  /** The grid actually moved from the previous cols/rows. */
  changed: boolean
}

export interface GridHost {
  xterm: () => XTerm | null
  fitAddon: () => FitAddon | null
  wrapper: () => HTMLElement | null
  ownership: () => TerminalOwnership
  transactions: () => TerminalTransactions
  pump: () => TerminalWritePump
  paneVisible: () => boolean
  isDestroyed: () => boolean
  isMouseModeEnabled: () => boolean
  markOp: (op: string) => void
  /** Send a resize on the wire; false when not the owner / not connected. */
  sendResize: (cols: number, rows: number) => boolean
}

const MAX_GRID_COLS = 1000
const MAX_GRID_ROWS = 300
const SETTLE_DELAYS_MS = [50, 120, 250, 450, 700]
const ZERO_SIZE_RETRY_MS = 250
const ZERO_SIZE_MAX_RETRIES = 120

export class TerminalGrid {
  private refitRaf = 0
  private lastCols = 0
  private lastRows = 0
  private settleTimeouts: ReturnType<typeof setTimeout>[] = []
  private settleRaf = 0
  private settleGeneration = 0
  private zeroSizeTimer: ReturnType<typeof setTimeout> | null = null
  private zeroSizeRetries = 0
  private applyingGrid = false
  private queuedGrid: { cols: number; rows: number; reason: string } | null = null
  private fitQueued = false
  private followingPeer = false
  private peerFollowGen = 0
  private peerFollowTimer: ReturnType<typeof setTimeout> | null = null

  constructor(private readonly host: GridHost) {}

  /** Coalesce refit requests into one animation frame. */
  refit() {
    if (!this.host.fitAddon() || !this.host.wrapper()) return
    if (this.refitRaf) return
    this.refitRaf = requestAnimationFrame(() => {
      this.refitRaf = 0
      this.doFitAndResize()
    })
  }

  followPeerResize(cols: number, rows: number) {
    if (this.host.isDestroyed() || !this.host.xterm() || !this.host.fitAddon()) return
    if (cols < 2 || rows < 2) return
    // The peer claimed ownership. Follow its grid; the next trusted input on
    // this device reclaims. Cancel pending claims so they cannot fire later.
    this.host.ownership().setPeerGrid(cols, rows)
    recordThrottled(
      'term.resize.peer',
      { cols, rows, visible: this.host.paneVisible(), owner: this.host.ownership().isOwner },
      250
    )
    // Never resize a display:none xterm; it is applied when visible.
    if (!this.host.paneVisible()) {
      this.followingPeer = false
      this.peerFollowGen++
      if (this.peerFollowTimer) {
        clearTimeout(this.peerFollowTimer)
        this.peerFollowTimer = null
      }
      return
    }
    if (this.refitRaf) {
      cancelAnimationFrame(this.refitRaf)
      this.refitRaf = 0
    }
    for (const h of this.settleTimeouts) clearTimeout(h)
    this.settleTimeouts = []
    if (this.settleRaf) {
      cancelAnimationFrame(this.settleRaf)
      this.settleRaf = 0
    }
    this.settleGeneration++
    this.applyGrid(cols, rows, 'peer')
    const heightChanged = rows !== this.lastRows
    this.lastCols = cols
    this.lastRows = rows
    if (heightChanged && !this.host.isMouseModeEnabled()) {
      this.host.markOp('term.scroll')
      this.host.xterm()?.scrollToBottom()
      this.host.markOp('term.scroll.done')
      this.host.pump().pin()
    }
    const gen = ++this.peerFollowGen
    this.followingPeer = true
    if (this.peerFollowTimer) {
      clearTimeout(this.peerFollowTimer)
      this.peerFollowTimer = null
    }
    this.peerFollowTimer = window.setTimeout(() => {
      this.peerFollowTimer = null
      if (this.host.isDestroyed() || gen !== this.peerFollowGen) return
      this.followingPeer = false
      // Ownership is unchanged: a follower cannot reclaim by settling alone.
      this.settleRefit()
    }, 500) as unknown as ReturnType<typeof setTimeout>
  }

  settleRefit(): TerminalFit | null {
    if (this.followingPeer) return null
    if (
      this.host.isDestroyed() ||
      !this.host.fitAddon() ||
      !this.host.xterm() ||
      !this.host.wrapper()
    ) {
      return null
    }
    // Buffered Output was encoded at the current geometry; fitting now would
    // shift it. sync_end / replay_end re-arms the ladder.
    if (this.host.transactions().active) return null
    const own = this.host.ownership()
    const hasOwnerGrid = own.knownCols >= 2 && own.knownRows >= 2
    const dims = own.isOwner
      ? this.fitLocal()
      : hasOwnerGrid
        ? this.applyOwnerGrid()
        : this.fitLocal()
    if (!dims) return null
    if (this.host.transactions().snapshotPending) {
      this.host.transactions().maybeSendSnapshotRequest()
    }
    own.maybeSendQueued()
    if (own.isOwner && (dims.cols !== own.knownCols || dims.rows !== own.knownRows)) {
      this.host.sendResize(dims.cols, dims.rows)
    }
    return dims
  }

  /** Fit to this device's wrapper. Returns whether the grid actually moved. */
  fitLocal(): TerminalFit | null {
    const fitAddon = this.host.fitAddon()
    const xterm = this.host.xterm()
    const wrapper = this.host.wrapper()
    if (!fitAddon || !xterm || !wrapper) return null
    const rect = wrapper.getBoundingClientRect()
    if (rect.width === 0 || rect.height === 0) {
      // Flex chain collapsed; poll until it recovers rather than stranding the
      // terminal on a blank grid until an external reflow.
      this.scheduleZeroSizeRetry()
      return null
    }
    // Refuse pathological layouts before fit() allocates a huge WebGL canvas.
    const proposed = fitAddon.proposeDimensions?.()
    if (proposed && (proposed.cols > MAX_GRID_COLS || proposed.rows > MAX_GRID_ROWS)) {
      console.warn(
        `[dinotty] refusing oversized fit ${proposed.cols}x${proposed.rows}; wrapper may be unbounded`
      )
      return null
    }
    if (this.applyingGrid) {
      this.fitQueued = true
      return null
    }
    this.clearZeroSizeRetry()
    this.applyingGrid = true
    this.host.markOp(`term.fit ${xterm.cols}x${xterm.rows}`)
    try {
      fitAddon.fit()
    } catch {
      return null
    } finally {
      this.applyingGrid = false
      this.host.markOp(`term.fit.done ${this.host.xterm()?.cols}x${this.host.xterm()?.rows}`)
    }
    const current = this.host.xterm()
    if (!current) return null
    const cols = current.cols
    const rows = current.rows
    if (cols < 2 || rows < 2) return null
    const changed = cols !== this.lastCols || rows !== this.lastRows
    const heightChanged = rows !== this.lastRows
    this.lastCols = cols
    this.lastRows = rows
    if (heightChanged && !this.host.isMouseModeEnabled()) {
      this.host.markOp('term.scroll')
      current.scrollToBottom()
      this.host.markOp('term.scroll.done')
      this.host.pump().pin()
    }
    if (this.fitQueued) {
      this.fitQueued = false
      this.refit()
    }
    return { cols, rows, changed }
  }

  /**
   * Single entry point for direct `xterm.resize` calls. Serializes re-entrant
   * requests and leaves hidden panes alone (the WebGL freeze suspect).
   */
  applyGrid(cols: number, rows: number, reason: string): boolean {
    const xterm = this.host.xterm()
    if (!xterm) return false
    if (cols < 2 || rows < 2) return false
    if (cols > MAX_GRID_COLS || rows > MAX_GRID_ROWS) {
      console.warn(
        `[dinotty] refusing oversized terminal grid ${cols}x${rows} (${reason}); wrapper may be unbounded`
      )
      return false
    }
    if (!this.host.paneVisible()) return false
    if (this.applyingGrid) {
      this.queuedGrid = { cols, rows, reason }
      return false
    }
    this.applyingGrid = true
    let changed = false
    this.host.markOp(`term.resize ${cols}x${rows} ${reason}`)
    try {
      if (xterm.cols !== cols || xterm.rows !== rows) {
        xterm.resize(cols, rows)
        changed = true
      }
    } catch {
      changed = false
    } finally {
      this.applyingGrid = false
      this.host.markOp(`term.resize.done ${cols}x${rows} ${reason}`)
    }
    const queued = this.queuedGrid
    this.queuedGrid = null
    if (queued) this.applyGrid(queued.cols, queued.rows, queued.reason)
    return changed
  }

  /** Apply the owner's grid to a non-owner pane (letterbox / follow). */
  applyOwnerGrid(): TerminalFit | null {
    const xterm = this.host.xterm()
    if (!xterm) return null
    const own = this.host.ownership()
    if (own.knownCols < 2 || own.knownRows < 2) return null
    if (!this.host.paneVisible()) return null
    const cols = own.knownCols
    const rows = own.knownRows
    const changed = cols !== this.lastCols || rows !== this.lastRows
    if (xterm.cols === cols && xterm.rows === rows) {
      this.lastCols = cols
      this.lastRows = rows
      return { cols, rows, changed }
    }
    const heightChanged = rows !== this.lastRows
    if (!this.applyGrid(cols, rows, 'owner')) return null
    this.lastCols = cols
    this.lastRows = rows
    if (heightChanged && !this.host.isMouseModeEnabled()) {
      xterm.scrollToBottom()
      this.host.pump().pin()
    }
    return { cols, rows, changed }
  }

  scheduleSettleResize() {
    for (const h of this.settleTimeouts) clearTimeout(h)
    this.settleTimeouts = []
    if (this.settleRaf) cancelAnimationFrame(this.settleRaf)
    this.settleRaf = 0
    const generation = ++this.settleGeneration
    const sample = () => {
      if (this.host.isDestroyed() || generation !== this.settleGeneration) return
      this.settleRefit()
    }
    this.settleRaf = requestAnimationFrame(() => {
      this.settleRaf = 0
      sample()
    })
    for (const delay of SETTLE_DELAYS_MS) {
      this.settleTimeouts.push(setTimeout(sample, delay))
    }
  }

  scheduleZeroSizeRetry() {
    if (this.zeroSizeTimer) return
    if (this.zeroSizeRetries >= ZERO_SIZE_MAX_RETRIES) {
      console.warn(
        `[dinotty] terminal wrapper still 0×0 after ${this.zeroSizeRetries} retries (~${Math.round((this.zeroSizeRetries * ZERO_SIZE_RETRY_MS) / 1000)}s); giving up, will recover on next ResizeObserver event`
      )
      this.zeroSizeRetries = 0
      return
    }
    this.zeroSizeRetries++
    this.zeroSizeTimer = setTimeout(() => {
      this.zeroSizeTimer = null
      if (this.host.isDestroyed()) return
      this.refit()
    }, ZERO_SIZE_RETRY_MS) as unknown as ReturnType<typeof setTimeout>
  }

  clearZeroSizeRetry() {
    if (this.zeroSizeTimer) {
      clearTimeout(this.zeroSizeTimer)
      this.zeroSizeTimer = null
    }
    this.zeroSizeRetries = 0
  }

  doFitAndResize(force = false) {
    if (this.followingPeer) return
    if (!this.host.fitAddon() || !this.host.xterm() || !this.host.wrapper()) return
    // Buffered Output was encoded at the current geometry; fit after it closes.
    if (this.host.transactions().active) return
    const own = this.host.ownership()
    const hasOwnerGrid = own.knownCols >= 2 && own.knownRows >= 2
    const dims = own.isOwner
      ? this.fitLocal()
      : hasOwnerGrid
        ? this.applyOwnerGrid()
        : this.fitLocal()
    if (!dims) return
    // A recovered 0×0 wrapper may owe a snapshot request; fire it even when the
    // geometry did not change, or the pane stays blank.
    if (this.host.transactions().snapshotPending) {
      this.host.transactions().maybeSendSnapshotRequest()
    }
    own.maybeSendQueued()
    // A non-owner only follows; it never resizes the PTY.
    if (!own.isOwner) return
    if (!force && !dims.changed) return
    this.host.sendResize(dims.cols, dims.rows)
  }

  /** Cancel rAF/timeouts on destroy. */
  cancelTimers() {
    if (this.refitRaf) cancelAnimationFrame(this.refitRaf)
    this.refitRaf = 0
    for (const h of this.settleTimeouts) clearTimeout(h)
    this.settleTimeouts = []
    if (this.settleRaf) cancelAnimationFrame(this.settleRaf)
    this.settleRaf = 0
    if (this.zeroSizeTimer) clearTimeout(this.zeroSizeTimer)
    this.zeroSizeTimer = null
    if (this.peerFollowTimer) clearTimeout(this.peerFollowTimer)
    this.peerFollowTimer = null
  }
}
