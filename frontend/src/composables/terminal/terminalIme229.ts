// Non-composition keyCode-229 handling: the helper textarea is snapshotted
// before the key and diffed after it, because xterm's own diff fallback loses
// IME commits on several platforms. The same snapshot/diff owner also handles
// iPad dictation tail replacements; their event lifecycles must not overlap.
//
// State and lifecycle live here; the host supplies the textarea, composition
// flag and the byte emitter, and the event wiring stays in useTerminal.
import { normalizeTerminalTextareaSelection, terminalTextareaEdit } from '../../utils/terminalInput'

export type Ime229Owner = 'key' | 'tail-replacement'

export interface TailReplacement {
  data: string
  value: string
  sawRaw: boolean
}

export interface Ime229Host {
  /** Current helper textarea, or null before attach / after destroy. */
  textarea: () => HTMLTextAreaElement | null
  /** True while an IME composition is in flight. */
  isComposing: () => boolean
  applicationCursorKeysMode: () => boolean
  /**
   * True when a key-owned edit without printable text must be dropped
   * (iPadOS clears the helper textarea mid-cycle).
   */
  shouldDropEmptyKeyEdit: (data: string) => boolean
  /** Deliver committed bytes; `fromIme229` marks the diagnostics source. */
  emit: (data: string) => void
}

interface Baseline {
  value: string
  selectionStart: number
  selectionEnd: number
}

const FALLBACK_FLUSH_MS = 80

export class TerminalIme229 {
  private baseline: Baseline | null = null
  private timer: ReturnType<typeof setTimeout> | null = null
  owner: Ime229Owner | null = null
  /** Last observed `InputEvent.data`, authoritative if the diff is empty. */
  inputData: string | null = null
  tailReplacement: TailReplacement | null = null

  constructor(private readonly host: Ime229Host) {}

  get baselineActive(): boolean {
    return this.baseline != null
  }

  start(owner: Ime229Owner = 'key') {
    const textarea = this.host.textarea()
    if (!textarea || this.baseline != null) return
    this.owner = owner
    this.baseline = {
      value: textarea.value,
      selectionStart: textarea.selectionStart,
      selectionEnd: textarea.selectionEnd,
    }
    this.armFallback()
  }

  armFallback() {
    if (this.timer) clearTimeout(this.timer)
    this.timer = setTimeout(() => {
      this.timer = null
      this.flush(true)
    }, FALLBACK_FLUSH_MS)
  }

  flush(clearEmpty: boolean) {
    const before = this.baseline
    const textarea = this.host.textarea()
    if (!before || !textarea || this.host.isComposing()) {
      this.clear()
      return
    }
    const observed = {
      value: textarea.value,
      selectionStart: textarea.selectionStart,
      selectionEnd: textarea.selectionEnd,
    }
    const after = normalizeTerminalTextareaSelection(before, observed, this.inputData)
    let data = terminalTextareaEdit(before, after, this.host.applicationCursorKeysMode())
    // WebKit can deliver the confirm keydown after compositionend; the DOM
    // diff then reconstructs nothing, and inputData is the only copy of the
    // committed word.
    if (!data && this.inputData) data = this.inputData
    if (data && this.owner === 'key' && this.host.shouldDropEmptyKeyEdit(data)) {
      this.clear()
      return
    }
    if (!data && !clearEmpty) return
    if (
      after.selectionStart !== observed.selectionStart ||
      after.selectionEnd !== observed.selectionEnd
    ) {
      textarea.setSelectionRange(after.selectionStart, after.selectionEnd)
    }
    this.clear()
    if (data) this.host.emit(data)
  }

  clear() {
    if (this.timer) clearTimeout(this.timer)
    this.timer = null
    this.baseline = null
    this.inputData = null
    this.owner = null
    this.tailReplacement = null
  }
}
