import {
  LEGACY_HUD_KEY,
  LEGACY_RECORDING_KEY,
  OP_KEY,
  RECORDING_KEY,
  flushOpBreadcrumb,
  heapMb,
  isWebglDisabled,
  loadEvents,
  markRecoveredFromCrash,
  record,
  recorderState,
  safeGet,
  safeSet,
  type DebugEvent,
} from './debugRecorderState'
import { setPanelVisible } from './debugRecorderPanel'

/**
 * Recorder install/uninstall: the WebSocket wrapper, lifecycle listeners, the
 * stall/heartbeat tickers, boot-time crash detection and the hotkey entry
 * point. Recording is off until an explicit opt-in (see `useDebugRecorder`).
 */

const HEARTBEAT_MS = 5000
// A 2s gap between 250ms ticks means the main thread stopped servicing timers;
// anything shorter is a slow frame, not a freeze.
const STALL_MS = 2000
const TICK_MS = 250
const RESIZE_RECORD_MS = 250

function redactPath(path: string): string {
  return path.replace(/([?&](?:token|access_token|code)=)[^&]*/gi, '$1redacted')
}

function flagValue(source: string, name: string): string | null {
  const match = new RegExp('(?:^|[#&?])' + name + '(?:=([^&]*))?(?=$|[&])', 'i').exec(source)
  if (!match) return null
  if (match[1] === undefined) return '1'
  try {
    return decodeURIComponent(match[1])
  } catch {
    return match[1]
  }
}

function debugModeFromLocation(): 'on' | 'off' | null {
  let query = ''
  try {
    const params = new URLSearchParams(window.location.search)
    if (params.has('debug')) query = params.get('debug') || '1'
  } catch {
    /* ignore malformed URL */
  }
  const value = query || flagValue(window.location.hash, 'debug')
  if (!value) return null
  if (value === '0' || value === 'off' || value === 'false') return 'off'
  return 'on'
}

function installSocketRecorder(): void {
  if (recorderState.socketRecorderInstalled) return
  recorderState.socketRecorderInstalled = true
  const RealWebSocket = window.WebSocket
  if (!RealWebSocket) return

  const Wrapped = function (
    this: unknown,
    url: string | URL,
    protocols?: string | string[]
  ): WebSocket {
    const socket =
      protocols === undefined ? new RealWebSocket(url) : new RealWebSocket(url, protocols)
    let path = redactPath(String(url))
    try {
      const parsed = new URL(String(url), window.location.href)
      path = redactPath(parsed.pathname + parsed.search)
    } catch {
      /* keep redacted raw */
    }
    if (recorderState.recording) {
      recorderState.sockets.add(socket)
      recorderState.socketPaths.set(socket, path)
      recorderState.socketMsgCounts.set(socket, 0)
    }

    socket.addEventListener('open', () => record('ws-open', { p: path }))
    socket.addEventListener('message', () => {
      if (!recorderState.recording) return
      recorderState.totalMessages += 1
      recorderState.lastMessageAt = Date.now()
      recorderState.socketMsgCounts.set(
        socket,
        (recorderState.socketMsgCounts.get(socket) ?? 0) + 1
      )
    })
    socket.addEventListener('error', () => record('ws-error', { p: path }))
    socket.addEventListener('close', (event) => {
      recorderState.sockets.delete(socket)
      record('ws-close', {
        p: path,
        code: event.code,
        clean: event.wasClean,
        msgs: recorderState.socketMsgCounts.get(socket) ?? 0,
      })
    })
    return socket
  }

  Object.defineProperties(Wrapped, {
    prototype: { value: RealWebSocket.prototype },
    CONNECTING: { value: RealWebSocket.CONNECTING },
    OPEN: { value: RealWebSocket.OPEN },
    CLOSING: { value: RealWebSocket.CLOSING },
    CLOSED: { value: RealWebSocket.CLOSED },
  })
  window.WebSocket = Wrapped as unknown as typeof WebSocket
}

function installLifecycleRecorder(): void {
  if (recorderState.lifecycleRecorderInstalled) return
  recorderState.lifecycleRecorderInstalled = true

  document.addEventListener('visibilitychange', () => {
    // Browsers may report `hidden` around the unload sequence; skip it once
    // pagehide has started so `pagehide` stays the last stored event (the
    // clean-shutdown marker the next load looks for).
    if (recorderState.pageHiding && document.visibilityState === 'hidden') return
    record('vis', { v: document.visibilityState }, true)
  })
  window.addEventListener('focus', () => record('focus'))
  window.addEventListener('blur', () => record('blur'))
  // Flushed synchronously: this is the marker that distinguishes a clean close
  // (or reload) from the renderer being killed after a freeze.
  window.addEventListener('pagehide', () => {
    recorderState.pageHiding = true
    record('pagehide', undefined, true)
  })
  window.addEventListener('pageshow', (event) => {
    recorderState.pageHiding = false
    record('pageshow', { persisted: (event as PageTransitionEvent).persisted })
  })
  // Resizing is the reported trigger, so keep its dimensions in the log. Rate
  // limited: a drag fires ~60 events/s and must not swamp the ring buffer.
  window.addEventListener('resize', () => {
    const now = Date.now()
    if (now - recorderState.lastResizeRecordAt < RESIZE_RECORD_MS) return
    recorderState.lastResizeRecordAt = now
    record(
      'resize',
      {
        w: window.innerWidth,
        h: window.innerHeight,
        dpr: window.devicePixelRatio,
      },
      true
    )
  })
}

function startMonitors(): void {
  if (recorderState.heartbeatTimer) window.clearInterval(recorderState.heartbeatTimer)
  if (recorderState.tickTimer) window.clearInterval(recorderState.tickTimer)

  if (recorderState.longTaskObserver) {
    recorderState.longTaskObserver.disconnect()
    recorderState.longTaskObserver = null
  }
  if ('PerformanceObserver' in window) {
    try {
      recorderState.longTaskObserver = new PerformanceObserver((list) => {
        for (const entry of list.getEntries()) {
          if (entry.duration >= 200) {
            record('longtask', {
              ms: Math.round(entry.duration),
              start: Math.round(entry.startTime),
            })
          }
        }
      })
      recorderState.longTaskObserver.observe({ entryTypes: ['longtask'] })
    } catch {
      recorderState.longTaskObserver = null
    }
  }

  // Stall detector. Timers are coalesced while the main thread is blocked, so
  // after a freeze this callback observes one tick whose gap equals the freeze
  // length. That is how a hang that recovered becomes a log entry.
  recorderState.lastTickAt = performance.now()
  recorderState.persistedHotFamily = null
  recorderState.tickTimer = window.setInterval(() => {
    const now = performance.now()
    const gap = now - recorderState.lastTickAt
    recorderState.lastTickAt = now
    if (gap >= STALL_MS) {
      // OP_KEY still holds the operation the previous transition marked: this
      // is the best available answer for "what was running when it froze".
      let frozenOp: string | null = null
      try {
        frozenOp = (JSON.parse(safeGet(OP_KEY) || 'null') as { n?: string } | null)?.n ?? null
      } catch {
        /* ignore malformed breadcrumb */
      }
      record('stall', { ms: Math.round(gap), frozenOp }, true)
    }
    flushOpBreadcrumb()
  }, TICK_MS)

  let lastTick = performance.now()
  recorderState.heartbeatTimer = window.setInterval(() => {
    const now = performance.now()
    recorderState.lastHeartbeatLag = Math.max(0, Math.round(now - lastTick - HEARTBEAT_MS))
    lastTick = now
    record(
      'hb',
      {
        lag: recorderState.lastHeartbeatLag,
        heap: heapMb(),
        ws: recorderState.sockets.size,
        msgs: recorderState.totalMessages,
        op: recorderState.lastOp?.n ?? null,
      },
      true
    )
  }, HEARTBEAT_MS)
}

function stopMonitors(): void {
  if (recorderState.heartbeatTimer) {
    window.clearInterval(recorderState.heartbeatTimer)
    recorderState.heartbeatTimer = 0
  }
  if (recorderState.tickTimer) {
    window.clearInterval(recorderState.tickTimer)
    recorderState.tickTimer = 0
  }
  if (recorderState.persistTimer) {
    window.clearTimeout(recorderState.persistTimer)
    recorderState.persistTimer = 0
  }
  recorderState.longTaskObserver?.disconnect()
  recorderState.longTaskObserver = null
  recorderState.lastOp = null
  recorderState.persistedHotFamily = null
  recorderState.writtenOp = '\u0000'
  safeSet(OP_KEY, null)
}

export function startRecording(): void {
  if (recorderState.recording) return
  recorderState.recording = true
  safeSet(RECORDING_KEY, '1')
  loadEvents()
  installSocketRecorder()
  installLifecycleRecorder()
  startMonitors()
  record(
    'boot',
    {
      ua: navigator.userAgent,
      screen: window.screen.width + 'x' + window.screen.height,
      cores: navigator.hardwareConcurrency,
      webgl: !isWebglDisabled(),
    },
    true
  )
}

export function stopRecording(): void {
  if (!recorderState.recording) {
    setPanelVisible(false)
    return
  }
  record('stopped', undefined, true)
  recorderState.recording = false
  safeSet(RECORDING_KEY, '0')
  stopMonitors()
  setPanelVisible(false)
}

const CLEAN_ENDINGS = new Set(['pagehide', 'stopped', 'recovered', 'cleared'])

/** A backgrounded/hidden tab is not a freeze; accept it as a (soft) clean end. */
function isCleanEnding(last: DebugEvent): boolean {
  if (CLEAN_ENDINGS.has(last.e)) return true
  return last.e === 'vis' && (last.d as { v?: unknown } | undefined)?.v === 'hidden'
}

function detectAbnormalPreviousSession(): {
  last: DebugEvent
  ageMs: number
  op: string | null
} | null {
  loadEvents()
  const last = recorderState.events[recorderState.events.length - 1]
  if (!last || isCleanEnding(last)) return null
  const ageMs = Date.now() - last.t
  // Stale logs from another day are not a fresh crash; leave the panel hidden.
  if (ageMs < 0 || ageMs > 24 * 60 * 60 * 1000) return null
  let op: string | null = null
  try {
    const raw = safeGet(OP_KEY)
    if (raw) op = (JSON.parse(raw) as { n?: string } | null)?.n ?? null
  } catch {
    /* ignore malformed breadcrumb */
  }
  // Fallback: every event carries the in-flight op in `d.op`. If the OP_KEY
  // write was lost (or cleared), the last event still names the operation.
  if (!op) {
    const fallback = (last.d as { op?: unknown } | undefined)?.op
    if (typeof fallback === 'string') op = fallback
  }
  return { last, ageMs, op }
}

function syncFromLocation(): void {
  const mode = debugModeFromLocation()
  if (mode === 'on') {
    safeSet(LEGACY_HUD_KEY, null)
    startRecording()
    setPanelVisible(true)
    return
  }
  if (mode === 'off') {
    safeSet(LEGACY_HUD_KEY, null)
    safeSet(RECORDING_KEY, '0')
    stopRecording()
  }
}

function onDebugHotkey(event: KeyboardEvent): void {
  if (!(event.ctrlKey || event.metaKey) || !event.shiftKey || !event.altKey) return
  if (event.code !== 'KeyD') return
  // Capture phase: keep the chord away from xterm's textarea so it does not
  // also reach the PTY.
  event.preventDefault()
  event.stopPropagation()
  if (!recorderState.recording) startRecording()
  setPanelVisible(!recorderState.panelVisible)
}

function installHotkey(): void {
  document.addEventListener('keydown', onDebugHotkey, true)
  window.addEventListener('hashchange', syncFromLocation)
}

export function boot(): void {
  // The old `?debug=1` flag kept the panel on screen forever, and the v1
  // recording key was auto-written on every load. Neither records a user
  // choice, so drop both and start from the new explicit opt-in key.
  safeSet(LEGACY_HUD_KEY, null)
  safeSet(LEGACY_RECORDING_KEY, null)

  const mode = debugModeFromLocation()
  if (mode === 'on') {
    safeSet(RECORDING_KEY, '1')
  } else if (mode === 'off') {
    safeSet(RECORDING_KEY, '0')
  }

  installHotkey()

  // Recording is off by default. It only runs after an explicit opt-in —
  // `?debug=1`, the hotkey, or Settings → Diagnostics — and keeps running
  // across reloads until Stop / `?debug=0`.
  if (safeGet(RECORDING_KEY) !== '1') return

  const previous = detectAbnormalPreviousSession()
  startRecording()
  if (previous) {
    markRecoveredFromCrash(previous.op ? `${previous.last.e}@${previous.op}` : previous.last.e)
    record('recovered', { last: previous.last.e, ageMs: previous.ageMs, op: previous.op }, true)
  }
  // Never restore the panel at startup — it stays hidden until explicitly
  // requested (hotkey, Settings → Diagnostics, or an explicit `?debug=1`).
  // A previous session's unclean ending is still surfaced in the log itself
  // (`recovered` event + PREV=abnormal metric) once the panel is opened.
  if (mode === 'on') setPanelVisible(true)
}

/**
 * Touch-friendly entry point (Settings → Diagnostics). Starts the recorder if
 * needed and shows the panel; the panel's own Hide button hides it again.
 */
export function showDebugPanel(): void {
  if (!recorderState.recording) startRecording()
  setPanelVisible(true)
}

/** Toolbar entry point: shows the panel, or hides it if it is already open. */
export function toggleDebugPanel(): void {
  if (recorderState.panelVisible) {
    setPanelVisible(false)
    return
  }
  showDebugPanel()
}

// The panel's Stop button calls back here; late binding keeps the panel module
// free of a lifecycle import.
recorderState.stopHandler = stopRecording
