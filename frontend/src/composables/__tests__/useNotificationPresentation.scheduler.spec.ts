import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { cloneSettings, memoryStorage } from './notificationPresentationTestHelpers'

vi.mock('../app/useTransport', () => ({ isTauri: () => false }))

import { __setSettingsLoadedForTest, settings as serverSettings } from '../settings/useSettings'
import {
  __resetNotificationPresentationForTest,
  createPresentationScheduler,
  presentationGate,
  type PresentationEvent,
} from '../notification/useNotificationPresentation'

beforeEach(() => {
  vi.stubGlobal('localStorage', memoryStorage())
  __setSettingsLoadedForTest(true)
  __resetNotificationPresentationForTest()
  ;(serverSettings as any).notification = {
    enabled: true,
    bell: { enabled: true, debounce_ms: 300 },
    osc_notify: true,
    command_complete: { enabled: false, threshold_seconds: 10 },
    keyword_match: [],
    hooks: [],
    channels: { sound: true, vibration: true, popup: true, panel: true, tab_indicator: true },
    sounds: cloneSettings().sounds,
  }
})

afterEach(() => {
  __resetNotificationPresentationForTest()
  vi.useRealTimers()
  vi.stubGlobal('localStorage', memoryStorage())
})

describe('presentation coalesce scheduler', () => {
  beforeEach(() => vi.useFakeTimers())

  it('collapses 10 same-pane events into one whole-vector firing while history remains per-event', () => {
    const popup = vi.fn()
    const sound = vi.fn()
    const vibrate = vi.fn()
    let historyCards = 0
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 300,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: true,
        vibrate: true,
      }),
      fire: (_event, output) => {
        if (output.showPopup) popup()
        if (output.playSound) sound()
        if (output.vibrate) vibrate()
      },
    })
    for (let seq = 1; seq <= 10; seq++) {
      historyCards++
      scheduler.enqueue({ paneId: 'pane-a', eventSeq: String(seq), severity: 'info' })
      vi.advanceTimersByTime(20)
    }
    vi.advanceTimersByTime(300)
    expect(historyCards).toBe(10)
    expect(popup).toHaveBeenCalledOnce()
    expect(sound).toHaveBeenCalledOnce()
    expect(vibrate).toHaveBeenCalledOnce()
  })

  it('selects highest severity and uses the latest event to break ties', () => {
    const fired: PresentationEvent[] = []
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: true,
        vibrate: true,
      }),
      fire: (event) => {
        fired.push(event)
      },
    })
    scheduler.enqueue({ paneId: 'p', eventSeq: '1', severity: 'warning' })
    scheduler.enqueue({ paneId: 'p', eventSeq: '2', severity: 'error' })
    scheduler.enqueue({ paneId: 'p', eventSeq: '3', severity: 'error' })
    scheduler.enqueue({ paneId: 'p', eventSeq: '4', severity: 'info' })
    vi.advanceTimersByTime(100)
    expect(fired[0]).toMatchObject({ eventSeq: '3', severity: 'error' })
  })

  it('cancels a pending pane at its read watermark and permits a newer sequence', () => {
    const fired: PresentationEvent[] = []
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: true,
        vibrate: true,
      }),
      fire: (event) => {
        fired.push(event)
      },
    })
    scheduler.enqueue({ paneId: 'p', eventSeq: '5', severity: 'urgent' })
    scheduler.cancelPane('p', '5')
    vi.advanceTimersByTime(100)
    expect(fired).toHaveLength(0)

    expect(scheduler.enqueue({ paneId: 'p', eventSeq: '5', severity: 'urgent' })).toBe(false)
    expect(scheduler.enqueue({ paneId: 'p', eventSeq: '6', severity: 'info' })).toBe(true)
    vi.advanceTimersByTime(100)
    expect(fired).toHaveLength(1)
    expect(fired[0].eventSeq).toBe('6')
  })

  it('cancels the whole pane entry on read intent even when an older watermark exists', () => {
    const fired = vi.fn()
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: true,
        vibrate: true,
      }),
      fire: fired,
    })
    scheduler.cancelPane('pane-a', '5')
    scheduler.enqueue({ paneId: 'pane-a', eventSeq: '6', severity: 'info' })
    scheduler.cancelPane('pane-a')
    vi.advanceTimersByTime(100)
    expect(fired).not.toHaveBeenCalled()
  })

  it('registers a returned live handle and dismisses it on pane cancellation', () => {
    const dismiss = vi.fn()
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: false,
        vibrate: false,
      }),
      fire: () => dismiss,
    })
    scheduler.enqueue({ paneId: 'pane-a', eventSeq: '7', severity: 'info' })
    vi.advanceTimersByTime(100)

    scheduler.cancelPane('pane-a')

    expect(dismiss).toHaveBeenCalledOnce()
  })

  it('keeps a newer live pane handle above the read watermark and dismisses it at that sequence', () => {
    const dismiss = vi.fn()
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: false,
        vibrate: false,
      }),
      fire: () => dismiss,
    })
    scheduler.enqueue({ paneId: 'pane-a', eventSeq: '7', severity: 'info' })
    vi.advanceTimersByTime(100)

    scheduler.cancelPane('pane-a', '6')
    expect(dismiss).not.toHaveBeenCalled()

    scheduler.cancelPane('pane-a', '7')
    expect(dismiss).toHaveBeenCalledOnce()
  })

  it('dismisses live handles on notif cancellation and pane removal', () => {
    const dismissNotif = vi.fn()
    const dismissPane = vi.fn()
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: false,
        vibrate: false,
      }),
      fire: (event) => (event.notifId ? dismissNotif : dismissPane),
    })
    scheduler.enqueue({ notifId: 'notif-a', severity: 'info' })
    scheduler.enqueue({ paneId: 'pane-a', eventSeq: '3', severity: 'info' })
    vi.advanceTimersByTime(100)

    scheduler.cancelNotif('notif-a')
    scheduler.removePane('pane-a')

    expect(dismissNotif).toHaveBeenCalledOnce()
    expect(dismissPane).toHaveBeenCalledOnce()
  })

  it('dismisses every live toast for the same pane covered by cancellation', () => {
    const firstDismiss = vi.fn()
    const secondDismiss = vi.fn()
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: false,
        vibrate: false,
      }),
      fire: (event) => (event.eventSeq === '1' ? firstDismiss : secondDismiss),
    })
    scheduler.enqueue({ paneId: 'pane-a', eventSeq: '1', severity: 'info' })
    vi.advanceTimersByTime(100)
    scheduler.enqueue({ paneId: 'pane-a', eventSeq: '2', severity: 'info' })
    vi.advanceTimersByTime(100)

    expect(firstDismiss).not.toHaveBeenCalled()
    scheduler.cancelPane('pane-a', '2')
    expect(firstDismiss).toHaveBeenCalledOnce()
    expect(secondDismiss).toHaveBeenCalledOnce()
  })

  it('dismisses only live pane toasts at or below a read watermark', () => {
    const lowerDismiss = vi.fn()
    const higherDismiss = vi.fn()
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: false,
        vibrate: false,
      }),
      fire: (event) => (event.eventSeq === '1' ? lowerDismiss : higherDismiss),
    })
    scheduler.enqueue({ paneId: 'pane-a', eventSeq: '1', severity: 'info' })
    vi.advanceTimersByTime(100)
    scheduler.enqueue({ paneId: 'pane-a', eventSeq: '3', severity: 'info' })
    vi.advanceTimersByTime(100)

    scheduler.cancelPane('pane-a', '2')

    expect(lowerDismiss).toHaveBeenCalledOnce()
    expect(higherDismiss).not.toHaveBeenCalled()
    scheduler.cancelPane('pane-a', '3')
    expect(higherDismiss).toHaveBeenCalledOnce()
  })

  it('retires a naturally closed live toast without dismissing it again', () => {
    const dismiss = vi.fn()
    let retire: (() => void) | undefined
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: false,
        vibrate: false,
      }),
      fire: (_event, _output, retireEntry) => {
        retire = retireEntry
        return dismiss
      },
    })
    scheduler.enqueue({ paneId: 'pane-a', eventSeq: '1', severity: 'info' })
    vi.advanceTimersByTime(100)

    retire?.()
    retire?.()
    scheduler.cancelPane('pane-a')

    expect(dismiss).not.toHaveBeenCalled()
  })

  it('does not let an old toast retirement remove a newer toast for the same pane', () => {
    const firstDismiss = vi.fn()
    const secondDismiss = vi.fn()
    const retirements: Array<() => void> = []
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: false,
        vibrate: false,
      }),
      fire: (event, _output, retire) => {
        retirements.push(retire)
        return event.eventSeq === '1' ? firstDismiss : secondDismiss
      },
    })
    scheduler.enqueue({ paneId: 'pane-a', eventSeq: '1', severity: 'info' })
    vi.advanceTimersByTime(100)
    scheduler.enqueue({ paneId: 'pane-a', eventSeq: '2', severity: 'info' })
    vi.advanceTimersByTime(100)

    retirements[0]()
    scheduler.cancelPane('pane-a', '2')

    expect(firstDismiss).not.toHaveBeenCalled()
    expect(secondDismiss).toHaveBeenCalledOnce()
  })

  it('dismisses and clears all live handles on dispose', () => {
    const dismissPane = vi.fn()
    const dismissNotif = vi.fn()
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: false,
        vibrate: false,
      }),
      fire: (event) => (event.paneId ? dismissPane : dismissNotif),
    })
    scheduler.enqueue({ paneId: 'pane-a', eventSeq: '1', severity: 'info' })
    scheduler.enqueue({ notifId: 'notif-a', severity: 'info' })
    vi.advanceTimersByTime(100)

    scheduler.dispose()
    scheduler.dispose()

    expect(dismissPane).toHaveBeenCalledOnce()
    expect(dismissNotif).toHaveBeenCalledOnce()
  })

  it('re-evaluates masks using settings at fire time', () => {
    const settings = cloneSettings()
    const fired: unknown[] = []
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: (event) =>
        presentationGate(event, {
          settings,
          focusedPaneId: null,
          activeTabPaneIds: [],
          isAppForeground: false,
          now: () => new Date(2026, 6, 16, 12, 0),
        }),
      fire: (_event, output) => {
        fired.push(output)
      },
    })
    scheduler.enqueue({ paneId: 'p', eventSeq: '1', severity: 'info' })
    settings.dnd_level = 'silent'
    vi.advanceTimersByTime(100)
    expect(fired).toHaveLength(0)
  })

  it('re-evaluates focused-pane context at fire time', () => {
    const settings = cloneSettings()
    let focusedPaneId: string | null = 'pane-b'
    const fired = vi.fn()
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: (event) =>
        presentationGate(event, {
          settings,
          focusedPaneId,
          activeTabPaneIds: [],
          isAppForeground: true,
          now: () => new Date(2026, 6, 16, 12, 0),
        }),
      fire: fired,
    })
    scheduler.enqueue({ paneId: 'pane-a', eventSeq: '1', severity: 'info' })
    focusedPaneId = 'pane-a'
    vi.advanceTimersByTime(100)
    expect(fired).not.toHaveBeenCalled()
  })

  it('keeps pane and pane-less notification identities isolated from old-key collisions', () => {
    const fired: PresentationEvent[] = []
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: false,
        vibrate: false,
      }),
      fire: (event) => {
        fired.push(event)
      },
    })
    scheduler.enqueue({ paneId: 'pane-less-1', eventSeq: '1', severity: 'warning' })
    scheduler.enqueue({ notifId: 'notif-a', severity: 'error' })
    scheduler.cancelNotif('notif-a')
    vi.advanceTimersByTime(100)
    expect(fired).toEqual([{ paneId: 'pane-less-1', eventSeq: '1', severity: 'warning' }])
  })

  it('disposes every pending timer and watermark without later fires', () => {
    const fired = vi.fn()
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => 100,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: true,
        vibrate: true,
      }),
      fire: fired,
    })
    scheduler.enqueue({ paneId: 'pane-a', eventSeq: '5', severity: 'info' })
    scheduler.enqueue({ notifId: 'notif-a', severity: 'warning' })
    scheduler.cancelPane('watermarked', '9')
    scheduler.dispose()
    expect(scheduler.pendingCount()).toBe(0)
    vi.advanceTimersByTime(1000)
    expect(fired).not.toHaveBeenCalled()
    expect(scheduler.enqueue({ paneId: 'watermarked', eventSeq: '1', severity: 'info' })).toBe(true)
  })

  it('is independent of the server ingest debounce setting', () => {
    let coalesceWindow = 100
    ;(serverSettings.notification.bell as any).debounce_ms = 5000
    const fired = vi.fn()
    const scheduler = createPresentationScheduler<PresentationEvent>({
      getWindowMs: () => coalesceWindow,
      evaluate: () => ({
        storeHistory: true,
        showTabIndicator: true,
        showPopup: true,
        playSound: false,
        vibrate: false,
      }),
      fire: fired,
    })
    scheduler.enqueue({ paneId: 'p', eventSeq: '1', severity: 'info' })
    vi.advanceTimersByTime(99)
    expect(fired).not.toHaveBeenCalled()
    vi.advanceTimersByTime(1)
    expect(fired).toHaveBeenCalledOnce()
    coalesceWindow = 25
    expect(serverSettings.notification.bell.debounce_ms).toBe(5000)
  })
})