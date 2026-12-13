// The xterm write pump: a bounded queue drained a few chunks per frame so a
// fast stream cannot starve keyboard input, with a watchdog for xterm's
// silently-dropped write callbacks and a viewport pin that keeps following the
// tail until the user deliberately scrolls up.
export interface WritePumpHost {
  /** Write to xterm; `done` must be called exactly once (success or throw). */
  write: (data: string, done: () => void) => void
  /** False before attach / after destroy. */
  canWrite: () => boolean
  /** True when the viewport is at the bottom (following the tail). */
  atBottom: () => boolean
  scrollToBottom: () => void
  requestFrame: (callback: () => void) => void
  markOp: (op: string) => void
}

const MAX_WRITE_QUEUE = 64
const MAX_QUEUE_BYTES = 4 * 1024 * 1024
const SYNC_BATCH_LIMIT = 4
const MAX_CHUNK = 32 * 1024
const WRITE_WATCHDOG_MS = 1000

export class TerminalWritePump {
  private queue: string[] = []
  private writing = false
  private watchdog: ReturnType<typeof setTimeout> | null = null
  watchdogFires = 0
  /** Cross-batch viewport pin; a wheel-up deliberately un-pins it. */
  pinnedToBottom = true

  constructor(private readonly host: WritePumpHost) {}

  get queuedChunks(): number {
    return this.queue.length
  }

  enqueue(data: string) {
    if (!this.host.canWrite()) return
    // Cap depth and bytes: Tauri emit has no backpressure, and an unbounded
    // xterm.write callback chain starves input.
    if (this.queue.length >= MAX_WRITE_QUEUE) {
      this.queue = [this.queue.join('') + data]
    } else {
      this.queue.push(data)
    }
    let totalBytes = 0
    for (const chunk of this.queue) totalBytes += chunk.length
    while (totalBytes > MAX_QUEUE_BYTES && this.queue.length > 1) {
      const dropped = this.queue.shift()!
      totalBytes -= dropped.length
    }
    if (!this.writing) this.process()
  }

  pin() {
    this.pinnedToBottom = true
  }

  unpin() {
    this.pinnedToBottom = false
  }

  /** Drop queued output and any watchdog (reconnect, exit, destroy). */
  reset() {
    this.queue = []
    this.writing = false
    if (this.watchdog) {
      clearTimeout(this.watchdog)
      this.watchdog = null
    }
  }

  private process() {
    if (!this.host.canWrite() || this.queue.length === 0) {
      this.writing = false
      return
    }
    this.writing = true
    let processed = 0

    const processNext = () => {
      if (!this.host.canWrite() || this.queue.length === 0 || processed >= SYNC_BATCH_LIMIT) {
        // Self-heal: an un-pinned viewport that returned to the bottom must
        // resume following the tail (issue #268).
        if (!this.pinnedToBottom && this.host.canWrite() && this.host.atBottom()) {
          this.pinnedToBottom = true
        }
        // Read the pin fresh here: a wheel-up mid-batch flips it, and using a
        // batch-entry snapshot would override the user's scroll.
        if (this.pinnedToBottom && this.host.canWrite()) this.host.scrollToBottom()
        if (this.queue.length > 0) {
          this.host.requestFrame(() => this.process())
        } else {
          this.writing = false
        }
        return
      }
      processed++
      const chunk = this.queue.shift()!

      let advanced = false
      const advance = () => {
        if (advanced) return
        advanced = true
        if (this.watchdog) {
          clearTimeout(this.watchdog)
          this.watchdog = null
        }
        this.host.markOp('term.write.done')
        processNext()
      }
      // xterm can drop the callback without throwing when a resize interleaves
      // with a pending write; force-advance rather than strand the pump.
      this.watchdog = setTimeout(() => {
        this.watchdog = null
        this.watchdogFires++
        console.warn(
          `[dinotty] write pump watchdog fired (${this.watchdogFires}); xterm.write callback lost, force-advancing`
        )
        advance()
      }, WRITE_WATCHDOG_MS)

      this.host.markOp('term.write')
      if (chunk.length > MAX_CHUNK) {
        this.queue.unshift(chunk.slice(MAX_CHUNK))
        this.host.write(chunk.slice(0, MAX_CHUNK), advance)
      } else {
        this.host.write(chunk, advance)
      }
    }

    processNext()
  }
}
