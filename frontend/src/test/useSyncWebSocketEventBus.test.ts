import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { getAllLeaves, type PaneLayout, type TerminalTab } from '../types/pane'

/**
 * Characterization for the parts the message-split moved but the older tests
 * did not touch directly: the module-level subscription registries, the
 * workspace_list handshake that gates the first auto-created tab, and the
 * detached-window branch of `tab_list` / `tab_closed`.
 */

class MockWebSocket {
  static OPEN = 1
  static latest: MockWebSocket
  readyState = MockWebSocket.OPEN
  onopen: (() => void) | null = null
  onmessage: ((event: { data: string }) => void) | null = null
  onclose: ((event: { code: number; reason: string }) => void) | null = null
  onerror: (() => void) | null = null
  send = vi.fn()
  close = vi.fn()
  constructor(public url: string) {
    MockWebSocket.latest = this
  }
}
vi.stubGlobal('WebSocket', MockWebSocket)

vi.mock('../composables/shared/apiBase', () => ({
  getApiBase: async () => 'http://localhost',
  wsUrl: (path: string) => `ws://localhost${path}`,
  hasAuthToken: () => false,
}))
vi.mock('../composables/app/useTransport', () => ({ isTauri: () => false }))
vi.mock('../composables/plugin/usePluginLoader', () => ({ handlePluginChanged: vi.fn() }))
vi.mock('../composables/workspace/useWorkspaceApi', () => ({
  apiListWorkspaces: vi.fn(async () => []),
  apiCreateWorkspace: vi.fn(),
  apiUpdateWorkspace: vi.fn(),
  apiDeleteWorkspace: vi.fn(),
  apiActivateWorkspace: vi.fn(async () => {}),
  apiDeactivateWorkspace: vi.fn(async () => {}),
  apiReorderWorkspaces: vi.fn(),
}))

import {
  getClientId,
  onEvent,
  onMonitorData,
  onMonitorHistory,
  onNotification,
  onOpenFileViewer,
  onSuggestions,
  sendMarkRead,
  setPluginChangedHandler,
  useSyncWebSocket,
} from '../composables/sync/useSyncWebSocket'
import type { DetachedSyncOptions } from '../composables/sync/useSyncWebSocket'
import { useSessionStore } from '../stores/sessionStore'

const cleanups: Array<() => void> = []

afterEach(() => {
  cleanups.splice(0).forEach((cleanup) => cleanup())
  setPluginChangedHandler(null)
})

function leaf(paneId: string): PaneLayout {
  return { type: 'leaf', paneId, title: paneId, ratio: 1, zoomed: false }
}

async function setup(detached?: DetachedSyncOptions) {
  const session = useSessionStore()
  const newTab = vi.fn(async () => {})
  const subject = useSyncWebSocket({
    termRefs: {},
    persist: vi.fn(),
    focusActive: vi.fn(),
    newTab,
    detached,
  })
  await subject.connectSyncWS()
  const socket = MockWebSocket.latest
  const emit = (message: Record<string, unknown>) => {
    socket.onmessage?.({ data: JSON.stringify(message) })
  }
  // A fresh hello resets the handshake flags between tests.
  emit({ type: 'sync_hello', client_id: 'client-1' })
  return { session, subject, newTab, socket, emit }
}

describe('useSyncWebSocket event bus', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
  })

  it('delivers event, suggestion, monitor and viewer messages to subscribers', async () => {
    const { emit } = await setup()
    const events: unknown[] = []
    const suggestions: unknown[] = []
    const monitor: unknown[] = []
    const history: unknown[] = []
    const viewers: unknown[] = []
    cleanups.push(
      onEvent((e) => events.push(e)),
      onSuggestions((items) => suggestions.push(items)),
      onMonitorData((data) => monitor.push(data)),
      onMonitorHistory((data) => history.push(data)),
      onOpenFileViewer((msg) => viewers.push(msg))
    )

    emit({ type: 'event', event_name: 'ping', data: { n: 1 } })
    emit({ type: 'suggestions', items: [{ text: 'ls' }] })
    emit({ type: 'monitor_data', data: { cpu: 1 } })
    emit({ type: 'monitor_history', data: [{ cpu: 0 }] })
    emit({ type: 'open_file_viewer', request_id: 'r1', pane_id: 'p', path: 'a.html' })

    expect(events).toHaveLength(1)
    expect(suggestions).toEqual([[{ text: 'ls' }]])
    expect(monitor).toEqual([{ cpu: 1 }])
    expect(history).toEqual([[{ cpu: 0 }]])
    expect(viewers).toHaveLength(1)
  })

  it('stops delivering after the unsubscribe callback runs', async () => {
    const { emit } = await setup()
    const events: unknown[] = []
    const off = onEvent((e) => events.push(e))
    emit({ type: 'event', event_name: 'one', data: {} })
    off()
    emit({ type: 'event', event_name: 'two', data: {} })
    expect(events).toHaveLength(1)
  })

  it('routes notification-class messages to notification subscribers', async () => {
    const { emit } = await setup()
    const notifications: unknown[] = []
    cleanups.push(onNotification((msg) => notifications.push(msg)))

    emit({ type: 'resync_required', v: 1 })
    emit({ type: 'mark_read_result', requestId: 'r', results: [] })

    expect(notifications.map((msg) => (msg as { type: string }).type)).toEqual([
      'resync_required',
      'mark_read_result',
    ])
  })

  it('records the client id from sync_hello and forwards mark-read sends', async () => {
    const { socket, emit } = await setup()
    emit({ type: 'sync_hello', client_id: 'client-42' })
    expect(getClientId()).toBe('client-42')

    sendMarkRead({
      type: 'mark_read',
      v: 1,
      epoch: '',
      clientId: 'client-42',
      requestId: 'req-1',
      reason: 'manual',
      panes: [],
      notifs: [],
    } as never)

    expect(socket.send).toHaveBeenCalledOnce()
    expect(
      JSON.parse(String((socket.send as ReturnType<typeof vi.fn>).mock.calls[0][0]))
    ).toMatchObject({ type: 'mark_read', requestId: 'req-1' })
  })

  it('forwards plugin_changed to the late-bound handler', async () => {
    const { emit } = await setup()
    const changed = vi.fn()
    setPluginChangedHandler(changed)

    emit({ type: 'plugin_changed', plugin_id: 'demo', change: 'reload' })

    expect(changed).toHaveBeenCalledWith('demo', 'reload')
  })
})

describe('useSyncWebSocket workspace_list handshake', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
  })

  it('holds the first auto-created tab until workspace_list arrives', async () => {
    const { newTab, emit } = await setup()

    emit({ type: 'tab_list', tabs: [], active_pane_id: null })
    expect(newTab).not.toHaveBeenCalled()

    emit({ type: 'workspace_list', workspaces: [], active_workspace_id: null })
    expect(newTab).toHaveBeenCalledOnce()
  })

  it('creates the tab immediately when workspace_list came first', async () => {
    const { newTab, emit } = await setup()

    emit({ type: 'workspace_list', workspaces: [], active_workspace_id: null })
    emit({ type: 'tab_list', tabs: [], active_pane_id: null })

    expect(newTab).toHaveBeenCalledOnce()
  })

  it('falls back after three seconds without workspace_list', async () => {
    vi.useFakeTimers()
    try {
      const { newTab, emit } = await setup()

      emit({ type: 'tab_list', tabs: [], active_pane_id: null })
      vi.advanceTimersByTime(2999)
      expect(newTab).not.toHaveBeenCalled()

      vi.advanceTimersByTime(1)
      expect(newTab).toHaveBeenCalledOnce()
    } finally {
      vi.useRealTimers()
    }
  })
})

describe('useSyncWebSocket detached window', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
  })

  it('connects as a detached client and adopts only its own tab', async () => {
    const onTabClosed = vi.fn()
    const { session, socket, emit } = await setup({ tabId: 'tab-1', onTabClosed })

    expect(socket.url).toBe('ws://localhost/ws/sync?role=detached')

    emit({
      type: 'tab_list',
      tabs: [
        {
          tab_id: 'tab-1',
          pane_id: 'pane-1',
          layout: leaf('pane-1'),
          active_pane_id: 'pane-1',
          workspace_id: null,
        },
      ],
      active_pane_id: 'tab-1',
    })

    expect(session.tabs).toHaveLength(1)
    expect(session.tabs[0].paneId).toBe('tab-1')
    expect(session.activePaneId).toBeNull()
    expect(onTabClosed).not.toHaveBeenCalled()
  })

  it('replaces the layout when the server leaf set changed', async () => {
    const { session, emit } = await setup({ tabId: 'tab-1' })
    const split: PaneLayout = {
      type: 'split',
      id: 'root',
      direction: 'horizontal',
      children: [leaf('pane-1'), leaf('pane-2')],
      ratios: [0.5, 0.5],
    }

    emit({
      type: 'tab_list',
      tabs: [{ tab_id: 'tab-1', pane_id: 'pane-1', layout: leaf('pane-1'), workspace_id: null }],
      active_pane_id: null,
    })
    emit({
      type: 'tab_list',
      tabs: [{ tab_id: 'tab-1', pane_id: 'pane-1', layout: split, workspace_id: null }],
      active_pane_id: null,
    })

    const tab = session.tabs[0] as TerminalTab
    expect(getAllLeaves(tab.layout).map((l) => l.paneId)).toEqual(['pane-1', 'pane-2'])
  })

  it('asks the shell to close the window when its tab is gone', async () => {
    const onTabClosed = vi.fn()
    const { emit } = await setup({ tabId: 'tab-1', onTabClosed })

    emit({ type: 'tab_list', tabs: [], active_pane_id: null })
    expect(onTabClosed).toHaveBeenCalledWith('tab-1')

    onTabClosed.mockClear()
    emit({ type: 'tab_closed', pane_id: 'tab-1' })
    expect(onTabClosed).toHaveBeenCalledWith('tab-1')
  })

  it('ignores global tab creation and activation broadcasts', async () => {
    const { session, emit } = await setup({ tabId: 'tab-1' })

    emit({ type: 'tab_created', tab_id: 'other', pane_id: 'pane-2' })
    emit({ type: 'tab_activated', pane_id: 'pane-2' })

    expect(session.tabs).toHaveLength(0)
    expect(session.activePaneId).toBeNull()
  })
})
