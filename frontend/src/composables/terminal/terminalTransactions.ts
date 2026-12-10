// Output transaction handling shared by DEC mode 2026 (sync_begin/sync_end)
// and the fit-then-snapshot replay handshake (replay_begin/replay_end).
//
// A depth counter supports nesting: a sync_end arriving mid-replay defers the
// flush until replay_end closes the outer transaction. While depth > 0,
// server-side Output is held here instead of entering the write pump; on the
// outermost end the joined buffer is enqueued as a single write so xterm sees
// a coherent stream and does not repaint per chunk mid-redraw. The 8 MiB cap
// and the transaction watchdog bound a burst whose end event never arrives.
import type { SizeClaim } from '../../types/protocol'

export interface TransactionHost {
  enqueueWrite: (data: string) => void
  scheduleSettleResize: () => void
  scheduleZeroSizeRetry: () => void
  applyGrid: (cols: number, rows: number, reason: string) => void
  paneVisible: () => boolean
  /** Grid the wrapper proposes after a fit, or null when not measurable. */
  proposedGrid: () => { cols: number; rows: number } | null
  /** Grid xterm currently has (optionally fitting first), >= 2x2. */
  snapshotGrid: () => { cols: number; rows: number } | null
  /** Send snapshot_request; false when no transport accepted it. */
  sendSnapshot: (cols: number, rows: number, claim: boolean) => boolean
  markOp: (op: string) => void
  isDestroyed: () => boolean
  isOwner: () => boolean
  knownOwnerGrid: () => { cols: number; rows: number }
  setKnownOwnerGrid: (cols: number, rows: number) => void
  maybeSendClaim: () => void
}

const MAX_TRANSACTION_BYTES = 8 * 1024 * 1024
export const SNAPSHOT_RETRY_MS = 3000
const MAX_SNAPSHOT_ATTEMPTS = 3
export const TRANSACTION_WATCHDOG_MS = 5000

export class TerminalTransactions {
  private depth = 0
  private buffer: string[] = []
  private bytes = 0
  private snapshotRequestedSize: { cols: number; rows: number } | null = null
  private snapshotAttempts = 0
  private snapshotRetryTimer: ReturnType<typeof setTimeout> | null = null
  private transactionWatchdog: ReturnType<typeof setTimeout> | null = null
  private hiddenReplay = false
  /** True between replay_begin and replay_end; resizes are suppressed. */
  snapshotPending = false

  constructor(private readonly host: TransactionHost) {}

  get active(): boolean {
    return this.depth > 0
  }

  get depthCount(): number {
    return this.depth
  }

  get attemptCount(): number {
    return this.snapshotAttempts
  }

  get bufferedChunks(): number {
    return this.buffer.length
  }

  handleSyncBegin() {
    this.begin()
  }

  handleSyncEnd() {
    this.end()
    // Fitting was suppressed while sync was active; apply any wrapper change
    // now that the buffered bytes have landed.
    if (this.depth === 0) this.host.scheduleSettleResize()
  }

  handleReplayBegin(cols: number, rows: number) {
    this.clearSnapshotRetry()
    this.snapshotRequestedSize = { cols, rows }
    this.hiddenReplay = !this.host.paneVisible()
    this.host.markOp(`term.replay ${cols}x${rows}${this.hiddenReplay ? ' hidden' : ''}`)
    if (!this.hiddenReplay) {
      this.host.applyGrid(cols, rows, 'replay')
    }
    this.begin()
  }

  handleReplayEnd() {
    const hiddenReplay = this.hiddenReplay
    this.hiddenReplay = false
    const encoded = this.snapshotRequestedSize
    if (hiddenReplay) {
      // A display:none pane must not resize or repaint its WebGL xterm. Drop
      // the buffered snapshot; it is re-requested when visible.
      this.buffer = []
      this.bytes = 0
    }
    this.end()
    let mismatch = false
    if (this.host.isOwner() && this.snapshotRequestedSize) {
      const proposed = this.host.proposedGrid()
      if (
        proposed &&
        (proposed.cols !== this.snapshotRequestedSize.cols ||
          proposed.rows !== this.snapshotRequestedSize.rows)
      ) {
        mismatch = true
        console.warn(
          `[dinotty] replay_end size mismatch: snapshot ` +
            `${this.snapshotRequestedSize.cols}x${this.snapshotRequestedSize.rows}, ` +
            `wrapper now ${proposed.cols}x${proposed.rows} — re-requesting`
        )
      }
    } else if (!this.host.isOwner() && this.snapshotRequestedSize) {
      const owner = this.host.knownOwnerGrid()
      if (
        owner.cols >= 2 &&
        (this.snapshotRequestedSize.cols !== owner.cols ||
          this.snapshotRequestedSize.rows !== owner.rows)
      ) {
        mismatch = true
        console.warn(
          `[dinotty] replay_end owner-grid mismatch: snapshot ` +
            `${this.snapshotRequestedSize.cols}x${this.snapshotRequestedSize.rows}, ` +
            `owner now ${owner.cols}x${owner.rows} — re-requesting`
        )
      }
    }
    if (hiddenReplay) {
      this.snapshotRequestedSize = null
      this.snapshotPending = true
      this.snapshotAttempts = 0
      this.host.markOp(`term.replay.dropped hidden ${encoded?.cols}x${encoded?.rows}`)
      this.host.scheduleSettleResize()
      return
    }
    this.snapshotRequestedSize = null
    this.snapshotPending = false
    if (mismatch && this.snapshotAttempts < MAX_SNAPSHOT_ATTEMPTS) {
      this.snapshotAttempts++
      this.snapshotPending = true
      console.warn(
        `[dinotty] snapshot re-request ${this.snapshotAttempts}/${MAX_SNAPSHOT_ATTEMPTS}`
      )
    } else {
      this.snapshotAttempts = 0
    }
    // A claim that arrived during the replay can run now.
    this.host.maybeSendClaim()
    this.host.scheduleSettleResize()
  }

  append(data: string) {
    this.buffer.push(data)
    this.bytes += data.length
    if (this.bytes >= MAX_TRANSACTION_BYTES) {
      // Pathological burst: bound memory by flushing early. Depth stays > 0,
      // so later Output still diverts into a fresh buffer until the end.
      this.flush()
    }
  }

  begin() {
    this.depth++
    if (this.depth === 1) this.armWatchdog()
  }

  end() {
    if (this.depth === 0) return
    this.depth--
    if (this.depth === 0) {
      this.clearWatchdog()
      this.flush()
    }
  }

  flush() {
    if (this.buffer.length === 0) return
    const merged = this.buffer.join('')
    this.buffer = []
    this.bytes = 0
    this.host.enqueueWrite(merged)
  }

  /** Drop an in-flight transaction and resume live output (exit/reconnect). */
  abort() {
    this.clearWatchdog()
    this.depth = 0
    this.flush()
    this.snapshotRequestedSize = null
    this.snapshotPending = false
  }

  reset() {
    this.clearWatchdog()
    this.clearSnapshotRetry()
    this.depth = 0
    this.buffer = []
    this.bytes = 0
    this.snapshotRequestedSize = null
    this.snapshotPending = false
    this.snapshotAttempts = 0
  }

  private armWatchdog() {
    if (this.transactionWatchdog) return
    this.transactionWatchdog = setTimeout(() => {
      this.transactionWatchdog = null
      if (this.host.isDestroyed() || this.depth === 0) return
      console.warn(
        `[dinotty] transaction watchdog fired at depth ${this.depth}; flushing partial buffer`
      )
      this.depth = 0
      this.flush()
      this.snapshotRequestedSize = null
      this.snapshotPending = false
      this.host.scheduleSettleResize()
    }, TRANSACTION_WATCHDOG_MS)
  }

  private clearWatchdog() {
    if (this.transactionWatchdog) {
      clearTimeout(this.transactionWatchdog)
      this.transactionWatchdog = null
    }
  }

  clearSnapshotRetry() {
    if (this.snapshotRetryTimer) {
      clearTimeout(this.snapshotRetryTimer)
      this.snapshotRetryTimer = null
    }
  }

  /**
   * Retry a SnapshotRequest that produced no replay; the server drops Output
   * for a pending client, so a lost request would leave a blank pane.
   */
  private armSnapshotRetry() {
    this.clearSnapshotRetry()
    this.snapshotRetryTimer = setTimeout(() => {
      this.snapshotRetryTimer = null
      if (this.host.isDestroyed() || !this.snapshotPending) return
      if (this.snapshotAttempts >= MAX_SNAPSHOT_ATTEMPTS) {
        console.warn(
          `[dinotty] snapshot_request timed out after ${MAX_SNAPSHOT_ATTEMPTS} attempts; resuming live output`
        )
        this.snapshotRequestedSize = null
        this.snapshotPending = false
        this.host.scheduleSettleResize()
        return
      }
      this.snapshotAttempts++
      this.snapshotRequestedSize = null
      this.maybeSendSnapshotRequest()
      if (!this.snapshotRequestedSize) this.host.scheduleZeroSizeRetry()
    }, SNAPSHOT_RETRY_MS)
  }

  /** Send snapshot_request once the wrapper has a stable non-zero size. */
  maybeSendSnapshotRequest() {
    if (this.host.isDestroyed()) return
    if (!this.snapshotPending) return
    if (this.snapshotRequestedSize) return
    const grid = this.host.snapshotGrid()
    if (!grid) return
    this.snapshotRequestedSize = { cols: grid.cols, rows: grid.rows }
    if (this.host.isOwner()) this.host.setKnownOwnerGrid(grid.cols, grid.rows)
    if (this.host.sendSnapshot(grid.cols, grid.rows, this.host.isOwner())) {
      this.armSnapshotRetry()
    } else {
      this.snapshotRequestedSize = null
    }
  }

  /** Mark that a snapshot is owed (used on reconnect). */
  expectSnapshot() {
    this.snapshotPending = true
    this.snapshotAttempts = 0
  }
}

export type { SizeClaim }
