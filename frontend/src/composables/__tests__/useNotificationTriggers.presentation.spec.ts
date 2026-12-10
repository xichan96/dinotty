import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  createToastSpy,
  delta,
  memoryStorage,
  pane,
  raised,
  snapshot,
} from './notificationTriggersTestHelpers'

vi.stubGlobal('localStorage', memoryStorage())
vi.stubGlobal('sessionStorage', memoryStorage())
vi.stubGlobal('location', { protocol: 'http:', host: 'localhost' })

vi.mock('vue-toastification', () => ({
  TYPE: { INFO: 'info', SUCCESS: 'success', WARNING: 'warning', ERROR: 'error' },
}))
vi.mock('../settings/useI18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))
vi.mock('../app/useTransport', () => ({ isTauri: () => false }))

const syncMock = vi.hoisted(() => ({
  sentPayloads: [] as any[],
  clientId: 'client-test',
}))
vi.mock('../sync/useSyncWebSocket', () => ({
  onNotification: () => () => {},
  getClientId: () => syncMock.clientId,
  sendMarkRead: (payload: any) => {
    syncMock.sentPayloads.push(payload)
  },
}))

import { settings } from '../settings/useSettings'
import {
  __dispatchServerMessageForTest,
  __pendingPresentationCountForTest,
  __pendingRequestCountForTest,
  __resetForTest,
  __setPresentationEffectsForTest,
  evaluateActiveRead,
  markPaneReadIfUnread,
  markNotifsRead,
  markPanesRead,
  pushNotification,
  setActiveReadContext,
  setGoToPaneHandler,
  setToastInstance,
  useNotification,
} from '../notification/useNotification'
import { useNotificationPresentation } from '../notification/useNotificationPresentation'

beforeEach(() => {
  vi.useFakeTimers()
  __resetForTest()
  syncMock.sentPayloads = []
  syncMock.clientId = 'client-test'
  localStorage.clear()
  ;(settings as any).notification = {
    enabled: true,
    osc_notify: true,
    bell: { enabled: true },
    channels: { sound: false, vibration: false, panel: true, tab_indicator: false },
    sounds: {},
  }
  const presentation = useNotificationPresentation().settings
  presentation.channels.sound = false
  presentation.channels.vibration = false
  presentation.channels.panel = true
  vi.stubGlobal('navigator', { vibrate: vi.fn() })
})

afterEach(() => {
  vi.restoreAllMocks()
  __resetForTest()
  vi.useRealTimers()
})

describe('raised presentation pipeline', () => {
  it('stores every event but coalesces a 10-event same-pane burst to one presentation vector', () => {
    const toast = vi.fn()
    const sound = vi.fn()
    __setPresentationEffectsForTest({ playSound: sound })
    const vibrate = vi.mocked(navigator.vibrate)
    setToastInstance(toast)
    const local = useNotificationPresentation().settings
    local.coalesce_window_ms = 100
    local.channels.sound = true
    local.channels.vibration = true
    expect(local.channels.panel).toBe(true)
    const notif = useNotification()

    for (let seq = 1; seq <= 10; seq++) {
      __dispatchServerMessageForTest(raised({ eventSeq: String(seq), body: `event-${seq}` }))
      vi.advanceTimersByTime(10)
    }
    expect(notif.historyCount.value).toBe(10)
    expect(__pendingPresentationCountForTest()).toBe(1)
    expect(toast).not.toHaveBeenCalled()

    vi.advanceTimersByTime(100)
    expect(__pendingPresentationCountForTest()).toBe(0)
    expect(toast).toHaveBeenCalledOnce()
    expect(sound).toHaveBeenCalledOnce()
    expect(vibrate).toHaveBeenCalledOnce()
  })

  it('markPaneReadIfUnread dismisses the visible toast for that pane', () => {
    const toast = createToastSpy()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 0
    useNotification()
    __dispatchServerMessageForTest(snapshot('1', [pane('pane-a', '3')]))
    __dispatchServerMessageForTest(raised({ eventSeq: '3' }))
    vi.advanceTimersByTime(0)
    expect(toast).toHaveBeenCalledOnce()

    markPaneReadIfUnread('pane-a', 'focus')

    expect(toast.dismiss).toHaveBeenCalledWith('toast-1')
  })

  it('dismisses a visible local toast when a server state delta marks its pane read', () => {
    const toast = createToastSpy()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 0
    useNotification()
    __dispatchServerMessageForTest(snapshot('1', [pane('pane-a', '4')]))
    __dispatchServerMessageForTest(raised({ eventSeq: '4' }))
    vi.advanceTimersByTime(0)
    expect(toast).toHaveBeenCalledOnce()

    __dispatchServerMessageForTest(delta('2', [pane('pane-a', '4', '4')]))

    expect(toast.dismiss).toHaveBeenCalledWith('toast-1')
  })

  it('dismisses through the toast interface that created the live toast', () => {
    const creatingToast = createToastSpy()
    const replacementToast = createToastSpy()
    setToastInstance(creatingToast)
    useNotificationPresentation().settings.coalesce_window_ms = 0
    useNotification()
    __dispatchServerMessageForTest(snapshot('1', [pane('pane-a', '3')]))
    __dispatchServerMessageForTest(raised({ eventSeq: '3' }))
    vi.advanceTimersByTime(0)

    setToastInstance(replacementToast)
    markPaneReadIfUnread('pane-a', 'focus')

    expect(creatingToast.dismiss).toHaveBeenCalledWith('toast-1')
    expect(replacementToast.dismiss).not.toHaveBeenCalled()
  })

  it('retires a naturally closed toast without later dismissing it', () => {
    const toast = createToastSpy()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 0
    useNotification()
    __dispatchServerMessageForTest(snapshot('1', [pane('pane-a', '3')]))
    __dispatchServerMessageForTest(raised({ eventSeq: '3' }))
    vi.advanceTimersByTime(0)
    const options = toast.mock.calls[0][1] as any

    options.onClose()
    options.onClose()
    markPaneReadIfUnread('pane-a', 'focus')

    expect(toast.dismiss).not.toHaveBeenCalled()
  })

  it("does not let an old toast's onClose retire a newer toast for the same pane", () => {
    const toast = createToastSpy()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 0
    useNotification()
    __dispatchServerMessageForTest(snapshot('1', [pane('pane-a', '2')]))
    __dispatchServerMessageForTest(raised({ eventSeq: '1' }))
    vi.advanceTimersByTime(0)
    __dispatchServerMessageForTest(raised({ eventSeq: '2' }))
    vi.advanceTimersByTime(0)
    const firstOptions = toast.mock.calls[0][1] as any

    firstOptions.onClose()
    markPanesRead([{ paneId: 'pane-a', throughEventSeq: '2' }], 'focus')

    expect(toast.dismiss).toHaveBeenCalledTimes(1)
    expect(toast.dismiss).toHaveBeenCalledWith('toast-2')
  })

  it('dismisses its own toast before running the goTo button behavior', () => {
    const actions: string[] = []
    const toast = createToastSpy()
    toast.dismiss.mockImplementation(() => actions.push('dismiss'))
    setToastInstance(toast)
    setGoToPaneHandler(() => actions.push('goTo'))
    useNotificationPresentation().settings.coalesce_window_ms = 0
    useNotification()
    __dispatchServerMessageForTest(raised())
    vi.advanceTimersByTime(0)
    const content = toast.mock.calls[0][0] as any
    const goToButton = content.children.find(
      (child: any) => child?.children === 'notification.goTo'
    )

    goToButton.props.onClick()

    expect(toast.dismiss).toHaveBeenCalledWith('toast-1')
    expect(actions).toEqual(['dismiss', 'goTo'])
  })

  it('dismisses a pane card during its open coalesce window with no later presentation', () => {
    const toast = vi.fn()
    const sound = vi.fn()
    __setPresentationEffectsForTest({ playSound: sound })
    const vibrate = vi.mocked(navigator.vibrate)
    setToastInstance(toast)
    const local = useNotificationPresentation().settings
    local.coalesce_window_ms = 50
    local.channels.sound = true
    local.channels.vibration = true
    const notif = useNotification()

    __dispatchServerMessageForTest(raised({ eventSeq: '3' }))
    notif.dismissOne(notif.notifications.value[0].id)
    vi.advanceTimersByTime(50)

    expect(toast).not.toHaveBeenCalled()
    expect(sound).not.toHaveBeenCalled()
    expect(vibrate).not.toHaveBeenCalled()
    expect(__pendingPresentationCountForTest()).toBe(0)
  })

  it('markNotifsRead cancels a scheduled server-originated pane-less notification', () => {
    const toast = vi.fn()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 50
    useNotification()
    __dispatchServerMessageForTest(snapshot('1', [], [{ notifId: 'server-notif', read: false }]))
    __dispatchServerMessageForTest(raised({ pane_id: '', notifId: 'server-notif' }))

    markNotifsRead(['server-notif'], 'dismiss')
    vi.advanceTimersByTime(50)

    expect(toast).not.toHaveBeenCalled()
    expect(__pendingPresentationCountForTest()).toBe(0)
  })

  it('dismiss cancels a purely local fallback card under its local notif identity', () => {
    const toast = vi.fn()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 50
    const notif = useNotification()
    pushNotification({ type: 'error', body: 'network fallback', source: 'plugin' })
    const item = notif.notifications.value[0]
    expect(item.presentationIdentity).toEqual({ kind: 'notif', id: item.id })

    notif.dismissOne(item.id)
    vi.advanceTimersByTime(50)

    expect(toast).not.toHaveBeenCalled()
    expect(__pendingPresentationCountForTest()).toBe(0)
  })

  it('uses the active-leaf mask independently of authoritative active-read cancellation', () => {
    const toast = vi.fn()
    setToastInstance(toast)
    const local = useNotificationPresentation().settings
    local.coalesce_window_ms = 50
    expect(local.channels.panel).toBe(true)
    const notif = useNotification()
    setActiveReadContext({
      getActiveFocusedPaneId: () => 'pane-a',
      isAppForeground: () => true,
      getActiveTabPaneIds: () => ['pane-a'],
    })

    __dispatchServerMessageForTest(raised())
    expect(notif.historyCount.value).toBe(1)
    vi.advanceTimersByTime(50)
    expect(toast).not.toHaveBeenCalled()
    expect(__pendingRequestCountForTest()).toBe(0)
  })

  it('cancels pending presentation on local read and permits a later sequence above the watermark', () => {
    const toast = vi.fn()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 50
    useNotification()
    __dispatchServerMessageForTest(snapshot('1', [pane('pane-a', '5')]))
    __dispatchServerMessageForTest(raised({ eventSeq: '5' }))

    markPanesRead([{ paneId: 'pane-a', throughEventSeq: '5' }], 'focus')
    vi.advanceTimersByTime(50)
    expect(toast).not.toHaveBeenCalled()

    __dispatchServerMessageForTest(raised({ eventSeq: '6', body: 'new unread' }))
    vi.advanceTimersByTime(50)
    expect(toast).toHaveBeenCalledOnce()
  })

  it('cancels from mark_read_result arrival for a pane-less notification', () => {
    const toast = vi.fn()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 50
    useNotification()
    __dispatchServerMessageForTest(snapshot('1', [], [{ notifId: 'notif-a', read: false }]))
    markNotifsRead(['notif-a'], 'dismiss')
    const request = syncMock.sentPayloads[0]
    __dispatchServerMessageForTest(raised({ pane_id: '', notifId: 'notif-a' }))
    expect(__pendingPresentationCountForTest()).toBe(1)

    __dispatchServerMessageForTest({
      type: 'mark_read_result',
      requestId: request.requestId,
      epoch: 'epoch-a',
      appliedAtRevision: '1',
      results: [{ target: { notifId: 'notif-a' }, status: 'applied' }],
    })
    vi.advanceTimersByTime(50)
    expect(toast).not.toHaveBeenCalled()
  })

  it('cancels from a proving pane delta', () => {
    const toast = vi.fn()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 50
    useNotification()
    __dispatchServerMessageForTest(snapshot('1'))
    __dispatchServerMessageForTest(raised({ eventSeq: '4' }))
    __dispatchServerMessageForTest(delta('2', [pane('pane-a', '4', '4')]))
    vi.advanceTimersByTime(50)
    expect(toast).not.toHaveBeenCalled()
  })

  it('cancels from a proving pane snapshot', () => {
    const toast = vi.fn()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 50
    useNotification()
    __dispatchServerMessageForTest(snapshot('1'))
    __dispatchServerMessageForTest(raised({ eventSeq: '4' }))
    __dispatchServerMessageForTest(snapshot('2', [pane('pane-a', '4', '4')]))
    vi.advanceTimersByTime(50)
    expect(toast).not.toHaveBeenCalled()
  })

  it('cancels and fully removes pane scheduler state on a removal delta', () => {
    const toast = vi.fn()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 50
    useNotification()
    __dispatchServerMessageForTest(snapshot('1'))
    __dispatchServerMessageForTest(raised({ eventSeq: '9' }))
    __dispatchServerMessageForTest(
      delta('2', [
        {
          paneId: 'pane-a',
          latestEventSeq: null,
          readThroughSeq: null,
          firstUnreadAt: null,
          severity: null,
          removed: true,
        },
      ])
    )
    vi.advanceTimersByTime(50)
    expect(toast).not.toHaveBeenCalled()

    __dispatchServerMessageForTest(raised({ eventSeq: '1', body: 'reused pane id' }))
    vi.advanceTimersByTime(50)
    expect(toast).toHaveBeenCalledOnce()
  })

  it('local focus intent cancels before authoritative pane state exists without sending mark-read', () => {
    const toast = vi.fn()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 50
    useNotification()
    __dispatchServerMessageForTest(raised({ eventSeq: '3' }))
    markPaneReadIfUnread('pane-a', 'focus')
    expect(__pendingRequestCountForTest()).toBe(0)
    vi.advanceTimersByTime(50)
    expect(toast).not.toHaveBeenCalled()
  })

  it.each(['terminal_input', 'active_observed'] as const)(
    '%s cancels before authoritative pane state exists without sending mark-read',
    (reason) => {
      const toast = vi.fn()
      setToastInstance(toast)
      useNotificationPresentation().settings.coalesce_window_ms = 50
      useNotification()
      __dispatchServerMessageForTest(raised({ eventSeq: '3' }))

      if (reason === 'active_observed') {
        setActiveReadContext({
          getActiveFocusedPaneId: () => 'pane-a',
          isAppForeground: () => true,
          getActiveTabPaneIds: () => [],
        })
        evaluateActiveRead()
      } else {
        markPaneReadIfUnread('pane-a', reason)
      }

      expect(__pendingRequestCountForTest()).toBe(0)
      vi.advanceTimersByTime(50)
      expect(toast).not.toHaveBeenCalled()
      expect(__pendingPresentationCountForTest()).toBe(0)
    }
  )

  it('a pane mark_read_result arrival cancels that pane scheduler slot', () => {
    const toast = vi.fn()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 50
    useNotification()
    __dispatchServerMessageForTest(raised({ eventSeq: '4' }))

    __dispatchServerMessageForTest({
      type: 'mark_read_result',
      requestId: 'already-retired-request',
      epoch: 'epoch-a',
      appliedAtRevision: '1',
      results: [{ target: { paneId: 'pane-a' }, status: 'applied' }],
    })
    vi.advanceTimersByTime(50)

    expect(toast).not.toHaveBeenCalled()
    expect(__pendingPresentationCountForTest()).toBe(0)
  })

  it('cancels pane-less scheduling from notif read and removed state updates', () => {
    const toast = vi.fn()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 50
    useNotification()
    __dispatchServerMessageForTest(snapshot('1'))
    __dispatchServerMessageForTest(raised({ pane_id: '', notifId: 'notif-read' }))
    __dispatchServerMessageForTest(delta('2', [], [{ notifId: 'notif-read', read: true }]))
    __dispatchServerMessageForTest(raised({ pane_id: '', notifId: 'notif-removed' }))
    __dispatchServerMessageForTest(
      delta('3', [], [{ notifId: 'notif-removed', read: null, removed: true }])
    )
    vi.advanceTimersByTime(50)
    expect(toast).not.toHaveBeenCalled()
  })

  it('cancels pane and pane-less scheduling from card dismiss and clearAll', () => {
    const toast = vi.fn()
    setToastInstance(toast)
    useNotificationPresentation().settings.coalesce_window_ms = 50
    const notif = useNotification()
    __dispatchServerMessageForTest(snapshot('1'))

    __dispatchServerMessageForTest(raised({ pane_id: '', notifId: 'notif-dismiss' }))
    notif.dismissOne(notif.notifications.value[0].id)
    __dispatchServerMessageForTest(raised({ pane_id: '', notifId: 'notif-clear' }))
    __dispatchServerMessageForTest(raised({ paneId: 'pane-clear', eventSeq: '1' }))
    notif.clearAll()

    vi.advanceTimersByTime(50)
    expect(toast).not.toHaveBeenCalled()
    expect(__pendingPresentationCountForTest()).toBe(0)
  })
})