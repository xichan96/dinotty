import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { getAllLeaves, type PaneLayout, type TerminalTab } from '../types/pane'

// A layout arrives from the server as untyped JSON. These tests pin what the
// sync handler does with one that is not a layout at all: fall back where an
// absent layout already falls back. Before the check existed the payload went
// straight into the tree helpers, which threw, and the socket's catch-all
// dropped the rest of that message.

const mocks = vi.hoisted(() => ({
  apiActivateWorkspace: vi.fn(async () => {}),
}))

class MockWebSocket {
  static OPEN = 1
  /** The instance under test: the composable opens exactly one socket. */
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
  apiActivateWorkspace: mocks.apiActivateWorkspace,
  apiDeactivateWorkspace: vi.fn(async () => {}),
  apiReorderWorkspaces: vi.fn(),
}))

import { useSyncWebSocket } from '../composables/sync/useSyncWebSocket'
import { useWorkspaces } from '../composables/workspace/useWorkspaces'
import { useSessionStore } from '../stores/sessionStore'

function leaf(paneId: string): PaneLayout {
  return { type: 'leaf', paneId, title: paneId, ratio: 1, zoomed: false }
}

function layout(...ids: string[]): PaneLayout {
  return {
    type: 'split',
    id: `root-${ids.join('-')}`,
    direction: 'horizontal',
    children: ids.map(leaf),
    ratios: ids.map(() => 1 / ids.length),
  }
}

function makeTab(paneId: string, paneIds: string[]): TerminalTab {
  return {
    type: 'terminal',
    paneId,
    layout: layout(...paneIds),
    activePaneId: paneIds[paneIds.length - 1],
    paneMru: [...paneIds].reverse(),
    broadcastMode: false,
    broadcastActivity: 0,
  }
}

function terminalTab(session: ReturnType<typeof useSessionStore>, paneId: string): TerminalTab {
  const tab = session.tabs.find((candidate) => candidate.paneId === paneId)
  if (!tab || tab.type !== 'terminal') throw new Error(`no terminal tab ${paneId}`)
  return tab
}

function leafIds(tab: TerminalTab): string[] {
  return getAllLeaves(tab.layout).map((pane) => pane.paneId)
}

async function setup() {
  setActivePinia(createPinia())
  const session = useSessionStore()
  const tab = makeTab('tab-1', ['a', 'b', 'c'])
  session.tabs = [tab, makeTab('tab-stale', ['stale'])]
  session.activePaneId = tab.paneId
  const subject = useSyncWebSocket({
    termRefs: {},
    persist: vi.fn(),
    focusActive: vi.fn(),
    newTab: vi.fn(async () => {}),
  })
  await subject.connectSyncWS()
  const send = async (message: Record<string, unknown>): Promise<void> => {
    MockWebSocket.latest.onmessage?.({ data: JSON.stringify(message) })
    // The socket wrapper logs the handler's failure instead of rethrowing it
    // and hands nothing back to await, so drain the microtask queue as the
    // other sync-socket tests do.
    for (let i = 0; i < 10; i++) {
      await Promise.resolve()
    }
  }
  return { session, tab, send, subject }
}

describe('useSyncWebSocket server layouts', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    localStorage.clear()
    const workspaceState = useWorkspaces()
    workspaceState.workspaces.value = []
    workspaceState.activeWorkspaceId.value = null
  })

  it('drops a layout_updated whose layout is malformed, then keeps applying later ones', async () => {
    const { tab, send, subject } = await setup()
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const error = vi.spyOn(console, 'error').mockImplementation(() => {})
    const layoutBefore = tab.layout

    await send({
      type: 'layout_updated',
      pane_id: tab.paneId,
      layout: 'not a layout',
      active_pane_id: 'a',
    })

    expect(tab.layout).toBe(layoutBefore)
    expect(tab.paneMru).toEqual(['c', 'b', 'a'])
    // Rejected before the suppressed region opens, so nothing holds sends back.
    expect(subject.suppressSync).toBe(false)
    expect(warn).toHaveBeenCalledOnce()
    expect(warn).toHaveBeenCalledWith(expect.stringContaining('malformed layout'), 'tab-1')
    // It was turned away at the boundary, not thrown out of the handler.
    expect(error).not.toHaveBeenCalled()

    await send({
      type: 'layout_updated',
      pane_id: tab.paneId,
      layout: layout('a', 'c'),
      active_pane_id: 'c',
    })

    expect(leafIds(tab)).toEqual(['a', 'c'])
    expect(tab.activePaneId).toBe('c')
    expect(error).not.toHaveBeenCalled()
  })

  it('gives a tab_created message with a malformed layout a single-leaf tab', async () => {
    const { session, send } = await setup()
    const error = vi.spyOn(console, 'error').mockImplementation(() => {})

    await send({
      type: 'tab_created',
      tab_id: 'tab-2',
      pane_id: 'p-2',
      layout: { type: 'split' },
      cwd: null,
    })

    const created = terminalTab(session, 'tab-2')
    expect(leafIds(created)).toEqual(['p-2'])
    expect(created.activePaneId).toBe('p-2')
    // The server always sends `cwd`, `null` when it has none; the tab model
    // has no `null` cwd.
    expect(created.cwd).toBeUndefined()
    expect(error).not.toHaveBeenCalled()
  })

  it('falls back for malformed tab_list layouts without abandoning the sync', async () => {
    const { session, tab, send } = await setup()
    const error = vi.spyOn(console, 'error').mockImplementation(() => {})

    await send({
      type: 'tab_list',
      active_pane_id: 'a',
      tabs: [
        { tab_id: 'tab-1', pane_id: 'a', workspace_id: null, layout: layout('a', 'b', 'c') },
        // Two ways to be malformed: a split with nothing in it, and a leaf
        // whose pane id is not a string.
        { tab_id: 'tab-2', pane_id: 'p-2', workspace_id: null, layout: { type: 'split' } },
        { tab_id: 'tab-3', pane_id: 'p-3a', workspace_id: null, layout: layout('p-3a', 'p-3b') },
        {
          tab_id: 'tab-4',
          pane_id: 'p-4',
          workspace_id: null,
          layout: { type: 'leaf', paneId: 7 },
        },
      ],
    })

    // `tab-stale` is gone from the server: the prune at the end of the
    // handler ran, so the malformed entries did not cut the sync short.
    expect(session.tabs.map((candidate) => candidate.paneId)).toEqual([
      'tab-1',
      'tab-2',
      'tab-3',
      'tab-4',
    ])
    expect(leafIds(tab)).toEqual(['a', 'b', 'c'])
    expect(leafIds(terminalTab(session, 'tab-2'))).toEqual(['p-2'])
    expect(leafIds(terminalTab(session, 'tab-3'))).toEqual(['p-3a', 'p-3b'])
    expect(leafIds(terminalTab(session, 'tab-4'))).toEqual(['p-4'])
    expect(error).not.toHaveBeenCalled()
  })
})
