import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * Characterization for the opt-in hang recorder after the state/panel/
 * lifecycle split: the ring buffer and its localStorage mirror, the operation
 * breadcrumb, throttling, the WebGL switch and the HUD entry points.
 */

import {
  isWebglDisabled,
  markOp,
  recordEvent,
  recordThrottled,
  setWebglDisabled,
  startRecording,
  stopRecording,
  toggleDebugPanel,
} from '../composables/debug/useDebugRecorder'
import { recorderState } from '../composables/debug/debugRecorderState'

function resetState() {
  if (recorderState.recording) stopRecording()
  recorderState.events.length = 0
  recorderState.lastOp = null
  recorderState.persistedHotFamily = null
  recorderState.writtenOp = '\u0000'
  recorderState.throttledAt.clear()
  recorderState.recoveredFromCrash = false
  recorderState.recoveredLastEvent = ''
  localStorage.clear()
}

beforeEach(() => {
  resetState()
})

afterEach(() => {
  resetState()
  vi.useRealTimers()
})

describe('useDebugRecorder recording', () => {
  it('records a boot event, persists it and marks the opt-in key', () => {
    startRecording()

    expect(recorderState.recording).toBe(true)
    expect(recorderState.events.map((e) => e.e)).toEqual(['boot'])
    expect(JSON.parse(localStorage.getItem('dinotty_debug_events_v1')!)).toHaveLength(1)
    expect(localStorage.getItem('dinotty_debug_recording_v2')).toBe('1')

    stopRecording()

    expect(recorderState.recording).toBe(false)
    expect(recorderState.events.map((e) => e.e)).toEqual(['boot', 'stopped'])
    expect(localStorage.getItem('dinotty_debug_recording_v2')).toBe('0')
  })

  it('ignores events and throttled events while recording is off', () => {
    recordEvent('ignored')
    recordThrottled('ignored-too', {}, 0)
    expect(recorderState.events).toHaveLength(0)
  })

  it('rate-limits each throttled event name independently', () => {
    vi.useFakeTimers()
    startRecording()

    recordThrottled('resize.send', { n: 1 }, 500)
    recordThrottled('resize.send', { n: 2 }, 500)
    recordThrottled('claim.send', { n: 3 }, 500)

    expect(recorderState.events.filter((e) => e.e === 'resize.send')).toHaveLength(1)
    expect(recorderState.events.filter((e) => e.e === 'claim.send')).toHaveLength(1)

    vi.advanceTimersByTime(501)
    recordThrottled('resize.send', { n: 4 }, 500)
    expect(recorderState.events.filter((e) => e.e === 'resize.send')).toHaveLength(2)
  })

  it('keeps the ring buffer bounded', () => {
    vi.useFakeTimers()
    startRecording()

    for (let i = 0; i < 450; i += 1) recordEvent('tick', { i })

    expect(recorderState.events).toHaveLength(400)
    expect(recorderState.events[recorderState.events.length - 1].d).toMatchObject({ i: 449 })
  })
})

describe('useDebugRecorder operation breadcrumb', () => {
  it('writes the current operation synchronously and clears it', () => {
    startRecording()

    markOp('term.fit')
    expect(JSON.parse(localStorage.getItem('dinotty_debug_lastop_v1')!)).toMatchObject({
      n: 'term.fit',
    })

    markOp(null)
    // The breadcrumb is written as `null`, not removed; stopRecording removes it.
    expect(localStorage.getItem('dinotty_debug_lastop_v1')).toBe('null')
    expect(recorderState.lastOp).toBeNull()
  })

  it('writes the hot write/scroll family once on entry', () => {
    startRecording()

    markOp('term.write chunk-1')
    markOp('term.write chunk-2')

    expect(recorderState.lastOp?.n).toBe('term.write chunk-2')
    // The stored breadcrumb stays at the family entry until the next ticker.
    expect(JSON.parse(localStorage.getItem('dinotty_debug_lastop_v1')!).n).toBe(
      'term.write chunk-1'
    )
  })

  it('does nothing while recording is off', () => {
    markOp('term.fit')
    expect(recorderState.lastOp).toBeNull()
    expect(localStorage.getItem('dinotty_debug_lastop_v1')).toBeNull()
  })
})

describe('useDebugRecorder WebGL switch', () => {
  it('persists the WebGL disable flag independently of recording', () => {
    expect(isWebglDisabled()).toBe(false)
    setWebglDisabled(true)
    expect(isWebglDisabled()).toBe(true)
    expect(localStorage.getItem('dinotty_no_webgl')).toBe('1')
    setWebglDisabled(false)
    expect(isWebglDisabled()).toBe(false)
    expect(localStorage.getItem('dinotty_no_webgl')).toBeNull()
  })
})

describe('useDebugRecorder panel entry points', () => {
  it('opens and closes the HUD without stopping the recording', () => {
    toggleDebugPanel()
    expect(recorderState.recording).toBe(true)
    expect(recorderState.panelVisible).toBe(true)
    expect(document.getElementById('dinotty-debug-hud')).not.toBeNull()

    toggleDebugPanel()
    expect(recorderState.panelVisible).toBe(false)
    expect(recorderState.recording).toBe(true)
    expect(document.getElementById('dinotty-debug-hud')).toBeNull()
  })

  it('treats the exposed devtools clear/dump helpers as a view of the buffer', async () => {
    startRecording()
    recordEvent('one')
    const api = (
      window as unknown as { dinottyDebug: { dump: () => unknown[]; clear: () => void } }
    ).dinottyDebug

    expect(api.dump()).toHaveLength(2)
    api.clear()
    expect(api.dump()).toHaveLength(0)
  })
})

describe('useDebugRecorder crash recovery', () => {
  it('records a recovered marker when the previous session ended uncleanly', async () => {
    localStorage.setItem('dinotty_debug_recording_v2', '1')
    localStorage.setItem(
      'dinotty_debug_events_v1',
      JSON.stringify([{ t: Date.now() - 1000, s: 'old', e: 'boot' }])
    )
    localStorage.setItem('dinotty_debug_lastop_v1', JSON.stringify({ n: 'term.fit', t: 1 }))

    vi.resetModules()
    await import('../composables/debug/useDebugRecorder')
    const state = await import('../composables/debug/debugRecorderState')
    const lifecycle = await import('../composables/debug/debugRecorderLifecycle')

    expect(state.recorderState.recording).toBe(true)
    expect(state.recorderState.recoveredFromCrash).toBe(true)
    expect(state.recorderState.recoveredLastEvent).toBe('boot@term.fit')
    expect(state.recorderState.events.some((e) => e.e === 'recovered')).toBe(true)

    lifecycle.stopRecording()
    localStorage.clear()
  })
})
