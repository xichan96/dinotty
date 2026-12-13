/**
 * Shared mutable state and the recording primitives (ring buffer, operation
 * breadcrumb, localStorage mirror) for the opt-in hang recorder.
 *
 * This module owns no DOM, no timers-of-its-own beyond the throttled persist
 * timer and no socket/lifecycle listeners; `debugRecorderLifecycle` installs
 * those and `debugRecorderPanel` renders the HUD. Keeping the data here lets
 * both halves and the public `useDebugRecorder` surface read the same buffer
 * without a circular import.
 */

const EVENTS_KEY = 'dinotty_debug_events_v1'
// Opt-in marker. The v1 key was written unconditionally by the old always-on
// recorder, so a stored `1` there reflects the default, not a user choice.
export const RECORDING_KEY = 'dinotty_debug_recording_v2'
export const LEGACY_RECORDING_KEY = 'dinotty_debug_recording'
export const OP_KEY = 'dinotty_debug_lastop_v1'
const SUMMARY_KEY = 'dinotty_debug_summary_v1'
export const LEGACY_HUD_KEY = 'dinotty_debug_hud'
const NO_WEBGL_KEY = 'dinotty_no_webgl'
export const MAX_EVENTS = 400
const PERSIST_MS = 400
export const SESSION = 's' + Date.now().toString(36)

export type EventData = Record<string, unknown>

export interface DebugEvent {
  t: number
  s: string
  e: string
  d?: EventData
}

interface RecorderState {
  events: DebugEvent[]
  sockets: Set<WebSocket>
  socketPaths: WeakMap<WebSocket, string>
  socketMsgCounts: WeakMap<WebSocket, number>
  totalMessages: number
  lastMessageAt: number
  lastHeartbeatLag: number
  lastEventName: string
  lastEventAt: number
  /** Set when the previous page's stored log has no clean shutdown marker. */
  recoveredFromCrash: boolean
  recoveredLastEvent: string
  // Operation breadcrumb. Callers mark what they are about to do; the ticker
  // mirrors the current value to localStorage at most every TICK_MS, so a hard
  // freeze still leaves "this is what was running" on disk.
  lastOp: { n: string; t: number } | null
  // Sentinel so the first ticker pass writes the (empty) breadcrumb instead of
  // treating a stale value from the previous session as already written.
  writtenOp: string
  persistedHotFamily: 'term.write' | 'term.scroll' | null
  recording: boolean
  panelVisible: boolean
  eventsLoaded: boolean
  socketRecorderInstalled: boolean
  lifecycleRecorderInstalled: boolean
  heartbeatTimer: number
  tickTimer: number
  persistTimer: number
  lastResizeRecordAt: number
  lastTickAt: number
  pageHiding: boolean
  longTaskObserver: PerformanceObserver | null
  /** Latest throttled-event timestamps, owned by `recordThrottled`. */
  throttledAt: Map<string, number>
  /** HUD render callback; installed by the panel module while it is open. */
  panelRender: (() => void) | null
  /** Late-bound so the panel can stop the recorder without importing it. */
  stopHandler: (() => void) | null
}

export const recorderState: RecorderState = {
  events: [],
  sockets: new Set(),
  socketPaths: new WeakMap(),
  socketMsgCounts: new WeakMap(),
  totalMessages: 0,
  lastMessageAt: 0,
  lastHeartbeatLag: 0,
  lastEventName: '',
  lastEventAt: 0,
  recoveredFromCrash: false,
  recoveredLastEvent: '',
  lastOp: null,
  writtenOp: '\u0000',
  persistedHotFamily: null,
  recording: false,
  panelVisible: false,
  eventsLoaded: false,
  socketRecorderInstalled: false,
  lifecycleRecorderInstalled: false,
  heartbeatTimer: 0,
  tickTimer: 0,
  persistTimer: 0,
  lastResizeRecordAt: 0,
  lastTickAt: 0,
  pageHiding: false,
  longTaskObserver: null,
  throttledAt: new Map(),
  panelRender: null,
  stopHandler: null,
}

export function safeGet(key: string): string | null {
  try {
    return window.localStorage.getItem(key)
  } catch {
    return null
  }
}

export function safeSet(key: string, value: string | null): void {
  try {
    if (value === null) window.localStorage.removeItem(key)
    else window.localStorage.setItem(key, value)
  } catch {
    /* private mode / quota */
  }
}

// WebGL is a separate persisted switch: it has to work whether or not the
// recorder is on, because useTerminal reads it during construction.
export function isWebglDisabled(): boolean {
  return safeGet(NO_WEBGL_KEY) === '1'
}

export function setWebglDisabled(disabled: boolean): void {
  safeSet(NO_WEBGL_KEY, disabled ? '1' : null)
}

export function heapMb(): number | null {
  const memory = (performance as { memory?: { usedJSHeapSize: number } }).memory
  return memory ? Math.round(memory.usedJSHeapSize / 1048576) : null
}

export function loadEvents(): void {
  if (recorderState.eventsLoaded) return
  recorderState.eventsLoaded = true
  try {
    const raw = safeGet(EVENTS_KEY)
    if (!raw) return
    const parsed: unknown = JSON.parse(raw)
    if (!Array.isArray(parsed)) return
    for (const entry of parsed) {
      if (
        entry &&
        typeof entry === 'object' &&
        typeof (entry as DebugEvent).t === 'number' &&
        typeof (entry as DebugEvent).e === 'string'
      ) {
        recorderState.events.push({
          t: (entry as DebugEvent).t,
          s: String((entry as DebugEvent).s ?? 'prev'),
          e: (entry as DebugEvent).e,
          d: (entry as DebugEvent).d,
        })
      }
    }
    if (recorderState.events.length > MAX_EVENTS) {
      recorderState.events.splice(0, recorderState.events.length - MAX_EVENTS)
    }
  } catch {
    /* ignore malformed log */
  }
}

export function persist(): void {
  if (recorderState.persistTimer) {
    window.clearTimeout(recorderState.persistTimer)
    recorderState.persistTimer = 0
  }
  if (!recorderState.recording) return
  try {
    safeSet(EVENTS_KEY, JSON.stringify(recorderState.events.slice(-MAX_EVENTS)))
    safeSet(
      SUMMARY_KEY,
      JSON.stringify({
        at: Date.now(),
        session: SESSION,
        last: recorderState.lastEventName,
        lastAt: recorderState.lastEventAt,
        n: recorderState.events.length,
        op: recorderState.lastOp?.n ?? null,
        opAgeMs: recorderState.lastOp ? Date.now() - recorderState.lastOp.t : null,
        vis: document.visibilityState,
        crash: recorderState.recoveredFromCrash,
      })
    )
  } catch {
    /* quota */
  }
}

export function schedulePersist(): void {
  if (recorderState.persistTimer) return
  recorderState.persistTimer = window.setTimeout(() => {
    recorderState.persistTimer = 0
    persist()
  }, PERSIST_MS)
}

export function record(event: string, data?: EventData, flush = false): void {
  if (!recorderState.recording) return
  recorderState.events.push({
    t: Date.now(),
    s: SESSION,
    e: event,
    d: {
      ...(data ?? {}),
      vis: document.visibilityState,
      foc: document.hasFocus(),
      op: recorderState.lastOp?.n ?? undefined,
    },
  })
  if (recorderState.events.length > MAX_EVENTS) {
    recorderState.events.splice(0, recorderState.events.length - MAX_EVENTS)
  }
  recorderState.lastEventName = event
  recorderState.lastEventAt = Date.now()
  if (flush) persist()
  else schedulePersist()
  if (recorderState.panelVisible) recorderState.panelRender?.()
}

export function clearEvents(): void {
  recorderState.events.length = 0
}

/** Mark the operation currently running. Mirrored to storage immediately. */
export function markOp(name: string | null): void {
  if (!recorderState.recording) return
  if (name === null) {
    recorderState.lastOp = null
    recorderState.persistedHotFamily = null
    flushOpBreadcrumb()
    return
  }
  if (recorderState.lastOp?.n === name) {
    recorderState.lastOp.t = Date.now()
    return
  }
  recorderState.lastOp = { n: name, t: Date.now() }
  const hotFamily = name.startsWith('term.write')
    ? 'term.write'
    : name.startsWith('term.scroll')
      ? 'term.scroll'
      : null
  if (hotFamily) {
    // The write/scroll path runs many times per second. Persist once when
    // entering the family; the 250ms ticker keeps the latest member on disk.
    // A hard freeze still finds a useful breadcrumb without a storage write
    // per 32 KiB chunk.
    if (recorderState.persistedHotFamily !== hotFamily) {
      recorderState.persistedHotFamily = hotFamily
      flushOpBreadcrumb()
    }
    return
  }
  recorderState.persistedHotFamily = null
  // Written synchronously, before the operation starts: if the operation never
  // returns, this is the breadcrumb the next load (or a post-crash inspection)
  // reads. The write is a few dozen bytes, so per-transition cost is noise.
  flushOpBreadcrumb()
}

/** Append a one-off diagnostic event and flush it immediately. */
export function recordEvent(name: string, data?: EventData): void {
  record(name, data, true)
}

/**
 * Deferred, per-name rate-limited event. For hot paths (resize/claim) where
 * `recordEvent`'s immediate full-buffer localStorage write would be too
 * expensive, but the event sequence still matters for a later freeze.
 */
export function recordThrottled(name: string, data?: EventData, minMs = 500): void {
  if (!recorderState.recording) return
  const now = Date.now()
  if (now - (recorderState.throttledAt.get(name) ?? 0) < minMs) return
  recorderState.throttledAt.set(name, now)
  record(name, data)
}

/** Mirror the in-flight operation, at most once per tick. */
export function flushOpBreadcrumb(): void {
  if (!recorderState.recording) return
  const next = recorderState.lastOp ? recorderState.lastOp.n + '@' + recorderState.lastOp.t : ''
  if (next === recorderState.writtenOp) return
  recorderState.writtenOp = next
  safeSet(OP_KEY, JSON.stringify(recorderState.lastOp))
}

export function markRecoveredFromCrash(lastEvent: string): void {
  recorderState.recoveredFromCrash = true
  recorderState.recoveredLastEvent = lastEvent
}
