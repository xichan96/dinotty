import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'

import { delta, memoryStorage, pane, raised, snapshot } from './notificationTriggersTestHelpers'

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
  __pendingRequestCountForTest,
  __resetForTest,
  evaluateActiveRead,
  markPaneReadIfUnread,
  pushNotification,
  setActiveReadContext,
  useNotification,
} from '../notification/useNotification'
import { useNotificationPresentation } from '../notification/useNotificationPresentation'
import NotificationPanel from '../../components/notification/NotificationPanel.vue'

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

describe('active-read state triggers', () => {
  it.each([
    ['snapshot', () => snapshot('1', [pane('pane-a', '7')])],
    [
      'delta',
      () => {
        __dispatchServerMessageForTest(snapshot('1'))
        return delta('2', [pane('pane-a', '7')])
      },
    ],
  ])('marks an active foreground pane read from a %s without a raised envelope', (_, message) => {
    const notif = useNotification()
    setActiveReadContext({
      getActiveFocusedPaneId: () => 'pane-a',
      isAppForeground: () => true,
      getActiveTabPaneIds: () => ['pane-a'],
    })

    __dispatchServerMessageForTest(message())

    expect(notif.unreadByPane['pane-a']).toBeUndefined()
    expect(notif.unreadAttentionCount.value).toBe(0)
    expect(__pendingRequestCountForTest()).toBe(1)
    const sent = syncMock.sentPayloads
    expect(sent[sent.length - 1]).toMatchObject({
      reason: 'active_observed',
      panes: [{ paneId: 'pane-a', throughEventSeq: '7' }],
    })
  })

  it.each([
    ['backgrounded', 'pane-a', false, true],
    ['different focused pane', 'pane-b', true, true],
    ['unregistered context', 'pane-a', true, false],
  ])('does not active-read when %s', (_, focusedPaneId, foreground, registered) => {
    const notif = useNotification()
    if (registered) {
      setActiveReadContext({
        getActiveFocusedPaneId: () => focusedPaneId,
        isAppForeground: () => foreground,
        getActiveTabPaneIds: () => ['pane-a'],
      })
    }

    __dispatchServerMessageForTest(snapshot('1', [pane('pane-a', '4')]))

    expect(notif.unreadByPane['pane-a']).toBe('warning')
    expect(__pendingRequestCountForTest()).toBe(0)
  })

  it('does not emit a duplicate while the optimistic overlay masks the pane', () => {
    useNotification()
    setActiveReadContext({
      getActiveFocusedPaneId: () => 'pane-a',
      isAppForeground: () => true,
      getActiveTabPaneIds: () => ['pane-a'],
    })
    __dispatchServerMessageForTest(snapshot('1', [pane('pane-a', '5')]))
    __dispatchServerMessageForTest(delta('2', [pane('pane-a', '5')]))

    expect(__pendingRequestCountForTest()).toBe(1)
    expect(syncMock.sentPayloads).toHaveLength(1)
  })

  it('does not active-read an interim delta discarded while awaiting a snapshot', () => {
    useNotification()
    setActiveReadContext({
      getActiveFocusedPaneId: () => 'pane-a',
      isAppForeground: () => true,
      getActiveTabPaneIds: () => ['pane-a'],
    })
    __dispatchServerMessageForTest(snapshot('1'))
    __dispatchServerMessageForTest({ type: 'resync_required' })

    __dispatchServerMessageForTest(delta('2', [pane('pane-a', '5')]))

    expect(__pendingRequestCountForTest()).toBe(0)
    expect(syncMock.sentPayloads).toHaveLength(0)
  })

  it('active-reads a genuinely newer event above an existing overlay watermark', () => {
    useNotification()
    setActiveReadContext({
      getActiveFocusedPaneId: () => 'pane-a',
      isAppForeground: () => true,
      getActiveTabPaneIds: () => ['pane-a'],
    })
    __dispatchServerMessageForTest(snapshot('1', [pane('pane-a', '5')]))

    __dispatchServerMessageForTest(delta('2', [pane('pane-a', '6')]))

    expect(__pendingRequestCountForTest()).toBe(2)
    const sent = syncMock.sentPayloads
    expect(sent).toHaveLength(2)
    expect(sent[0]).toMatchObject({
      reason: 'active_observed',
      panes: [{ paneId: 'pane-a', throughEventSeq: '5' }],
    })
    expect(sent[1]).toMatchObject({
      reason: 'active_observed',
      panes: [{ paneId: 'pane-a', throughEventSeq: '6' }],
    })
  })

  it('does not re-emit active_observed when a proving read delta retires its overlay', () => {
    useNotification()
    setActiveReadContext({
      getActiveFocusedPaneId: () => 'pane-a',
      isAppForeground: () => true,
      getActiveTabPaneIds: () => ['pane-a'],
    })
    __dispatchServerMessageForTest(snapshot('1', [pane('pane-a', '5')]))

    __dispatchServerMessageForTest(delta('2', [pane('pane-a', '5', '5')]))

    expect(__pendingRequestCountForTest()).toBe(0)
    expect(syncMock.sentPayloads).toHaveLength(1)
  })

  it('can re-evaluate authoritative unread state independently on foreground gain', () => {
    useNotification()
    let foreground = false
    setActiveReadContext({
      getActiveFocusedPaneId: () => 'pane-a',
      isAppForeground: () => foreground,
      getActiveTabPaneIds: () => ['pane-a'],
    })
    __dispatchServerMessageForTest(snapshot('1', [pane('pane-a', '8')]))
    expect(__pendingRequestCountForTest()).toBe(0)

    foreground = true
    evaluateActiveRead()

    expect(__pendingRequestCountForTest()).toBe(1)
    expect(syncMock.sentPayloads[0]).toMatchObject({
      reason: 'active_observed',
      panes: [{ paneId: 'pane-a', throughEventSeq: '8' }],
    })
  })

  it('makes explicit trigger calls a no-op unless the masked projection is visibly unread', () => {
    useNotification()
    __dispatchServerMessageForTest(snapshot('1', [pane('pane-a', '3', '3')]))
    markPaneReadIfUnread('pane-a', 'focus')
    expect(__pendingRequestCountForTest()).toBe(0)

    __dispatchServerMessageForTest(delta('2', [pane('pane-a', '4', '3')]))
    markPaneReadIfUnread('pane-a', 'terminal_input')
    markPaneReadIfUnread('pane-a', 'terminal_input')
    expect(__pendingRequestCountForTest()).toBe(1)
    expect(syncMock.sentPayloads[0]).toMatchObject({
      reason: 'terminal_input',
      panes: [{ paneId: 'pane-a', throughEventSeq: '4' }],
    })
  })
})

describe('raised envelope compatibility', () => {
  it('accepts pane-less plugin notify regardless of osc_notify and never creates an empty pane key', () => {
    const notif = useNotification()
    ;(settings as any).notification.osc_notify = false
    __dispatchServerMessageForTest(snapshot('1'))

    __dispatchServerMessageForTest(
      raised({ pane_id: '', notifId: 'notif-1', eventSeq: '9', body: 'plugin message' })
    )

    expect(notif.historyCount.value).toBe(1)
    expect(notif.notifications.value[0]).toMatchObject({
      paneId: undefined,
      notifId: 'notif-1',
      source: 'plugin',
      body: 'plugin message',
    })
    expect(Object.prototype.hasOwnProperty.call(notif.unreadByPane, '')).toBe(false)
  })

  it('keeps osc_notify gating for legacy notify envelopes without notifId', () => {
    const notif = useNotification()
    ;(settings as any).notification.osc_notify = false
    __dispatchServerMessageForTest(snapshot('1'))
    __dispatchServerMessageForTest(raised())
    expect(notif.historyCount.value).toBe(0)
  })
})

describe('notification panel visibility', () => {
  it('keeps the clear action visible when both history and unread attention are empty', async () => {
    const notif = useNotification()
    const wrapper = mount(NotificationPanel, {
      props: { paneLabels: {} },
    })

    expect(notif.notifications.value).toEqual([])
    expect(notif.unreadAttentionCount.value).toBe(0)
    expect(wrapper.find('.panel-empty').exists()).toBe(true)
    expect(wrapper.find('.panel-clear').exists()).toBe(true)

    await wrapper.find('.panel-clear').trigger('click')

    expect(syncMock.sentPayloads).toEqual([])
    wrapper.unmount()
  })

  it('can clear authoritative unread attention when reconnect history is empty', async () => {
    const notif = useNotification()
    __dispatchServerMessageForTest(
      snapshot('1', [
        pane('pane-a', '1'),
        pane('pane-b', '2'),
        pane('pane-c', '3'),
        pane('pane-d', '4'),
      ])
    )
    notif.panelVisible.value = true
    const wrapper = mount(NotificationPanel, {
      props: { paneLabels: {} },
    })

    expect(notif.notifications.value).toEqual([])
    expect(notif.unreadAttentionCount.value).toBe(4)
    expect(wrapper.find('.panel-empty').exists()).toBe(true)

    await wrapper.find('.panel-clear').trigger('click')

    expect(notif.unreadAttentionCount.value).toBe(0)
    expect(syncMock.sentPayloads).toHaveLength(1)
    expect(syncMock.sentPayloads[0]).toMatchObject({ reason: 'clear_all' })
    wrapper.unmount()
  })

  it('hides the panel when a notification goto emits the pane target', async () => {
    const notif = useNotification()
    pushNotification({ type: 'info', body: 'done', paneId: 'pane-a' })
    notif.panelVisible.value = true
    const wrapper = mount(NotificationPanel, {
      props: { paneLabels: { 'pane-a': 'Pane A' } },
    })

    await wrapper.find('.notification-card').trigger('click')

    expect(wrapper.emitted('goto-pane')).toEqual([['pane-a']])
    expect(notif.panelVisible.value).toBe(false)
    wrapper.unmount()
  })

  it('hides 250ms after the last notification is removed', () => {
    const notif = useNotification()
    pushNotification({ type: 'info', body: 'done' })
    notif.panelVisible.value = true

    notif.dismissOne(notif.notifications.value[0].id)

    vi.advanceTimersByTime(249)
    expect(notif.panelVisible.value).toBe(true)
    vi.advanceTimersByTime(1)
    expect(notif.panelVisible.value).toBe(false)
  })

  it('stays visible when a notification arrives during the empty grace delay', () => {
    const notif = useNotification()
    pushNotification({ type: 'info', body: 'first' })
    notif.panelVisible.value = true
    notif.dismissOne(notif.notifications.value[0].id)

    vi.advanceTimersByTime(100)
    pushNotification({ type: 'info', body: 'second' })
    vi.advanceTimersByTime(150)

    expect(notif.panelVisible.value).toBe(true)
  })

  it('stays visible when opened while the notification list is already empty', () => {
    const notif = useNotification()

    notif.panelVisible.value = true
    vi.advanceTimersByTime(251)

    expect(notif.panelVisible.value).toBe(true)
  })

  it('hides after a cross-client projection prune empties the notification list', () => {
    const notif = useNotification()
    __dispatchServerMessageForTest(snapshot('1', [pane('pane-a', '5')]))
    __dispatchServerMessageForTest(raised({ eventSeq: '5' }))
    notif.panelVisible.value = true

    __dispatchServerMessageForTest(delta('2', [pane('pane-a', '5', '5')]))

    expect(notif.notifications.value).toEqual([])
    expect(notif.panelVisible.value).toBe(true)
    vi.advanceTimersByTime(250)
    expect(notif.panelVisible.value).toBe(false)
  })
})