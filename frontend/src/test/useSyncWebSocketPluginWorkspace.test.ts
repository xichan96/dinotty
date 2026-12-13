import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import type { PaneLayout, TerminalTab } from '../types/pane'

const mocks = vi.hoisted(() => ({
  apiActivateWorkspace: vi.fn(async () => {}),
  apiDeactivateWorkspace: vi.fn(async () => {}),
}))

let socket: MockWebSocket
class MockWebSocket {
  static OPEN = 1
  readyState = MockWebSocket.OPEN
  onopen: (() => void) | null = null
  onmessage: ((event: { data: string }) => void) | null = null
  onclose: ((event: { code: number; reason: string }) => void) | null = null
  onerror: (() => void) | null = null
  send = vi.fn()
  close = vi.fn()
  constructor(public url: string) {
    socket = this
  }
}
vi.stubGlobal('WebSocket', MockWebSocket)

class MemoryStorage {
  private values = new Map<string, string>()
  getItem(key: string) {
    return this.values.get(key) ?? null
  }
  setItem(key: string, value: string) {
    this.values.set(key, value)
  }
  removeItem(key: string) {
    this.values.delete(key)
  }
  clear() {
    this.values.clear()
  }
}
vi.stubGlobal('localStorage', new MemoryStorage())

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
  apiDeactivateWorkspace: mocks.apiDeactivateWorkspace,
  apiReorderWorkspaces: vi.fn(),
}))

import { useSyncWebSocket } from '../composables/sync/useSyncWebSocket'
import { useWorkspaces } from '../composables/workspace/useWorkspaces'
import { settings } from '../composables/settings/useSettings'
import { useSessionStore } from '../stores/sessionStore'

function leaf(paneId: string): PaneLayout {
  return { type: 'leaf', paneId: `${paneId}-leaf`, title: paneId, ratio: 1, zoomed: false }
}

function terminal(
  paneId: string,
  options: { workspaceId?: string | null; cwd?: string } = {}
): TerminalTab {
  return {
    type: 'terminal',
    paneId,
    layout: leaf(paneId),
    activePaneId: `${paneId}-leaf`,
    paneMru: [`${paneId}-leaf`],
    broadcastMode: false,
    broadcastActivity: 0,
    workspaceId: options.workspaceId as string | undefined,
    cwd: options.cwd,
  }
}

async function setup(
  initialTabs: TerminalTab[] = [],
  activePaneId: string | null = initialTabs[0]?.paneId ?? null
) {
  setActivePinia(createPinia())
  const session = useSessionStore()
  session.tabs = initialTabs
  session.activePaneId = activePaneId
  const workspaceState = useWorkspaces()
  workspaceState.workspaces.value = [
    { id: 'workspace-a', name: 'Workspace A', path: '/workspace/a', order: 0 },
    { id: 'workspace-b', name: 'Workspace B', path: '/workspace/b', order: 1 },
  ]
  workspaceState.activeWorkspaceId.value = 'workspace-a'
  const persist = vi.fn()
  const subject = useSyncWebSocket({
    termRefs: {},
    persist,
    focusActive: vi.fn(),
    newTab: vi.fn(async () => {}),
  })
  await subject.connectSyncWS()
  const emit = (message: Record<string, unknown>) => {
    socket.onmessage?.({ data: JSON.stringify(message) })
  }
  return { session, workspaceState, persist, emit }
}

describe('useSyncWebSocket plugin workspace attribution', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    localStorage.clear()
    mocks.apiActivateWorkspace.mockResolvedValue(undefined)
    mocks.apiDeactivateWorkspace.mockResolvedValue(undefined)
  })

  it('scenario 10: repairs workspaceId when tab_created pushes a plugin tab', async () => {
    const { session, emit } = await setup()
    emit({
      type: 'tab_created',
      tab_id: 'plugin:session-browser:workspace-a',
      pane_id: 'plugin-pane',
    })

    expect((session.tabs[0] as TerminalTab).workspaceId).toBe('workspace-a')
  })

  it('normalizes the default sentinel from workspace restore and activation broadcasts', async () => {
    const { workspaceState, emit } = await setup()

    emit({ type: 'workspace_list', workspaces: [], active_workspace_id: '__default__' })
    expect(workspaceState.activeWorkspaceId.value).toBeNull()

    workspaceState.activeWorkspaceId.value = 'workspace-a'
    emit({ type: 'workspace_activated', id: '__default__' })
    expect(workspaceState.activeWorkspaceId.value).toBeNull()
  })

  it('does not hop when a synchronized default close selects a default-root successor', async () => {
    const previousDefaultRoot = settings.default_workspace_root
    settings.default_workspace_root = '/workspace/default'
    try {
      const closed = terminal('default-closed', { cwd: '/workspace/default/closed' })
      const successor = terminal('default-successor', { cwd: '/workspace/default/successor' })
      const { session, workspaceState, emit } = await setup([closed, successor], closed.paneId)
      workspaceState.activeWorkspaceId.value = null

      emit({ type: 'tab_closed', pane_id: closed.paneId })

      await vi.waitFor(() => expect(session.activePaneId).toBe(successor.paneId))
      expect(workspaceState.activeWorkspaceId.value).toBeNull()
      expect(mocks.apiActivateWorkspace).not.toHaveBeenCalled()
      expect(mocks.apiDeactivateWorkspace).not.toHaveBeenCalled()
    } finally {
      settings.default_workspace_root = previousDefaultRoot
    }
  })

  it('scenario 11: backfills an existing tab and persists the repair', async () => {
    const existing = terminal('plugin:session-browser:workspace-a', { workspaceId: null })
    const { persist, emit } = await setup([existing])
    emit({
      type: 'tab_created',
      tab_id: existing.paneId,
      pane_id: existing.activePaneId,
    })

    expect(existing.workspaceId).toBe('workspace-a')
    expect(persist).toHaveBeenCalledOnce()
  })

  it('scenario 12: rebuilds corrupt saved plugin attribution from tab_id', async () => {
    const paneId = 'plugin:session-browser:workspace-b'
    localStorage.setItem(
      'dinotty_tabs',
      JSON.stringify({ tabs: [terminal(paneId, { workspaceId: null })] })
    )
    const { session, emit } = await setup()
    emit({
      type: 'tab_list',
      tabs: [{ tab_id: paneId, pane_id: `${paneId}-leaf` }],
      active_pane_id: null,
    })

    expect((session.tabs[0] as TerminalTab).workspaceId).toBe('workspace-b')
  })

  it('uses the explicit SSH workspace from tab_created instead of the shared profile', async () => {
    const { session, emit } = await setup()
    emit({
      type: 'tab_created',
      tab_id: 'ssh-tab',
      pane_id: 'ssh-pane',
      connection_id: 'shared-profile',
      workspace_id: 'workspace-b',
    })

    expect(session.tabs[0]).toMatchObject({
      connectionId: 'shared-profile',
      workspaceId: 'workspace-b',
    })
  })

  it('restores an existing SSH tab workspace from tab_list', async () => {
    const existing = terminal('ssh-tab')
    existing.connectionId = 'shared-profile'
    const { emit } = await setup([existing])
    emit({
      type: 'tab_list',
      tabs: [
        {
          tab_id: existing.paneId,
          pane_id: existing.activePaneId,
          connection_id: 'shared-profile',
          workspace_id: 'workspace-b',
        },
      ],
      active_pane_id: existing.activePaneId,
    })

    expect(existing.workspaceId).toBe('workspace-b')
  })

  it('clears a stale workspace when a full resync sends workspace_id: null', async () => {
    const existing = terminal('ssh-tab', { workspaceId: 'deleted-workspace' })
    const { persist, emit } = await setup([existing])

    emit({
      type: 'tab_list',
      tabs: [
        {
          tab_id: existing.paneId,
          pane_id: existing.activePaneId,
          workspace_id: null,
        },
      ],
      active_pane_id: existing.activePaneId,
    })

    expect(existing.workspaceId).toBeUndefined()
    await vi.waitFor(() => expect(persist).toHaveBeenCalled())
  })

  it('ignores a stale saved workspaceId when tab_list sends null for a new tab', async () => {
    localStorage.setItem(
      'dinotty_tabs',
      JSON.stringify({ tabs: [terminal('saved-tab', { workspaceId: 'workspace-a' })] })
    )
    const { session, emit } = await setup()

    emit({
      type: 'tab_list',
      tabs: [{ tab_id: 'saved-tab', pane_id: 'saved-tab-leaf', workspace_id: null }],
      active_pane_id: null,
    })

    expect((session.tabs[0] as TerminalTab).workspaceId).toBeUndefined()
  })

  it('keeps the local workspace when tab_list omits workspace_id (older payloads)', async () => {
    const existing = terminal('ssh-tab', { workspaceId: 'workspace-b' })
    const { emit } = await setup([existing])

    emit({
      type: 'tab_list',
      tabs: [{ tab_id: existing.paneId, pane_id: existing.activePaneId }],
      active_pane_id: existing.activePaneId,
    })

    expect(existing.workspaceId).toBe('workspace-b')
  })

  it('scenario 6: close-time read fallback attributes a missing field to a live workspace', async () => {
    const pluginTab = terminal('plugin:session-browser:workspace-b')
    const successor = terminal('workspace-b-successor', { workspaceId: 'workspace-b' })
    const other = terminal('workspace-a-other', { workspaceId: 'workspace-a' })
    const { session, workspaceState, emit } = await setup(
      [pluginTab, other, successor],
      pluginTab.paneId
    )
    workspaceState.activeWorkspaceId.value = 'workspace-b'
    emit({ type: 'tab_closed', pane_id: pluginTab.paneId })

    await vi.waitFor(() => expect(session.activePaneId).toBe(successor.paneId))
    expect(mocks.apiActivateWorkspace).not.toHaveBeenCalled()
  })

  it('scenario 7: a decoded stale workspace falls through to default without crashing', async () => {
    const pluginTab = terminal('plugin:session-browser:deleted-workspace')
    const defaultTab = terminal('default-successor')
    const { session, workspaceState, emit } = await setup([pluginTab, defaultTab], pluginTab.paneId)
    workspaceState.activeWorkspaceId.value = null
    emit({ type: 'tab_closed', pane_id: pluginTab.paneId })

    await vi.waitFor(() => expect(session.activePaneId).toBe(defaultTab.paneId))
    expect(mocks.apiActivateWorkspace).not.toHaveBeenCalled()
  })

  it('scenario 8: closing a corrupt-field plugin tab selects its origin-workspace successor', async () => {
    const pluginTab = terminal('plugin:session-browser:workspace-a', { workspaceId: null })
    const workspaceB = terminal('workspace-b-other', { workspaceId: 'workspace-b' })
    const workspaceA = terminal('workspace-a-successor', { workspaceId: 'workspace-a' })
    const { session, emit } = await setup([pluginTab, workspaceB, workspaceA], pluginTab.paneId)
    emit({ type: 'tab_closed', pane_id: pluginTab.paneId })

    await vi.waitFor(() => expect(session.activePaneId).toBe(workspaceA.paneId))
    expect(mocks.apiActivateWorkspace).not.toHaveBeenCalled()
  })

  it('scenario 9: after a failed hop, re-picks from the active workspace before position', async () => {
    const pluginTab = terminal('plugin:session-browser:workspace-b')
    const workspaceB = terminal('workspace-b-successor', { workspaceId: 'workspace-b' })
    const workspaceA = terminal('workspace-a-fallback', { workspaceId: 'workspace-a' })
    mocks.apiActivateWorkspace.mockRejectedValueOnce(new Error('hop failed'))
    const { session, emit } = await setup([pluginTab, workspaceB, workspaceA], pluginTab.paneId)
    emit({ type: 'tab_closed', pane_id: pluginTab.paneId })

    await vi.waitFor(() => expect(session.activePaneId).toBe(workspaceA.paneId))
    expect(mocks.apiActivateWorkspace).toHaveBeenCalledTimes(1)
    expect(mocks.apiActivateWorkspace).toHaveBeenCalledWith('workspace-b')
  })

  it('scenario 9: uses positional fallback last and attempts its workspace hop again', async () => {
    const pluginTab = terminal('plugin:session-browser:workspace-a')
    const workspaceB = terminal('workspace-b-positional', { workspaceId: 'workspace-b' })
    mocks.apiActivateWorkspace.mockRejectedValueOnce(new Error('first hop failed'))
    const { session, emit } = await setup([pluginTab, workspaceB], pluginTab.paneId)
    emit({ type: 'tab_closed', pane_id: pluginTab.paneId })

    await vi.waitFor(() => expect(mocks.apiActivateWorkspace).toHaveBeenCalledTimes(2))
    expect(mocks.apiActivateWorkspace).toHaveBeenNthCalledWith(1, 'workspace-b')
    expect(mocks.apiActivateWorkspace).toHaveBeenNthCalledWith(2, 'workspace-b')
    expect(session.activePaneId).toBe(workspaceB.paneId)
  })

  it('scenario 13: preserves the successful-hop behavior for a non-plugin tab', async () => {
    const workspaceA = terminal('normal-a', { workspaceId: 'workspace-a' })
    const workspaceB = terminal('normal-b', { workspaceId: 'workspace-b' })
    const { session, workspaceState, emit } = await setup(
      [workspaceA, workspaceB],
      workspaceA.paneId
    )
    emit({ type: 'tab_closed', pane_id: workspaceA.paneId })

    await vi.waitFor(() => expect(workspaceState.activeWorkspaceId.value).toBe('workspace-b'))
    expect(mocks.apiActivateWorkspace).toHaveBeenCalledOnce()
    expect(session.activePaneId).toBe(workspaceB.paneId)
  })

  it('scenario 14: gives a non-plugin failed hop positional fallback and a second attempt', async () => {
    const workspaceA = terminal('normal-a', { workspaceId: 'workspace-a' })
    const workspaceB = terminal('normal-b', { workspaceId: 'workspace-b' })
    mocks.apiActivateWorkspace.mockRejectedValueOnce(new Error('first hop failed'))
    const { session, emit } = await setup([workspaceA, workspaceB], workspaceA.paneId)
    emit({ type: 'tab_closed', pane_id: workspaceA.paneId })

    await vi.waitFor(() => expect(mocks.apiActivateWorkspace).toHaveBeenCalledTimes(2))
    expect(session.activePaneId).toBe(workspaceB.paneId)
  })

  it('scenario 15: a live stored field wins over a different decoded workspace', async () => {
    const pluginTab = terminal('plugin:session-browser:workspace-a', {
      workspaceId: 'workspace-b',
    })
    const workspaceA = terminal('workspace-a-first', { workspaceId: 'workspace-a' })
    const workspaceB = terminal('workspace-b-successor', { workspaceId: 'workspace-b' })
    const { session, workspaceState, emit } = await setup(
      [pluginTab, workspaceA, workspaceB],
      pluginTab.paneId
    )
    workspaceState.activeWorkspaceId.value = 'workspace-b'
    emit({ type: 'tab_closed', pane_id: pluginTab.paneId })

    await vi.waitFor(() => expect(session.activePaneId).toBe(workspaceB.paneId))
    expect(mocks.apiActivateWorkspace).not.toHaveBeenCalled()
  })

  it('scenario 16: a passive close decodes consistently without hopping workspaces', async () => {
    const active = terminal('workspace-a-active', { workspaceId: 'workspace-a' })
    const passivePlugin = terminal('plugin:session-browser:workspace-a', { workspaceId: null })
    const { session, workspaceState, emit } = await setup([active, passivePlugin], active.paneId)
    emit({ type: 'tab_closed', pane_id: passivePlugin.paneId })

    expect(session.tabs.map((tab) => tab.paneId)).toEqual([active.paneId])
    expect(session.activePaneId).toBe(active.paneId)
    expect(workspaceState.activeWorkspaceId.value).toBe('workspace-a')
    expect(mocks.apiActivateWorkspace).not.toHaveBeenCalled()
  })
})

describe('useSyncWebSocket tab workspace updates', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    localStorage.clear()
    mocks.apiActivateWorkspace.mockResolvedValue(undefined)
    mocks.apiDeactivateWorkspace.mockResolvedValue(undefined)
  })

  it('applies and clears an explicit workspace assignment', async () => {
    const tab = terminal('tab-1', { workspaceId: 'workspace-a' })
    const { session, persist, emit } = await setup([tab])

    emit({ type: 'tab_workspace_updated', tab_id: 'tab-1', workspace_id: 'workspace-b' })
    expect((session.tabs[0] as TerminalTab).workspaceId).toBe('workspace-b')

    emit({ type: 'tab_workspace_updated', tab_id: 'tab-1', workspace_id: null })
    expect((session.tabs[0] as TerminalTab).workspaceId).toBeUndefined()
    expect(persist).toHaveBeenCalledTimes(2)
  })

  it('carries workspace_id from tab_list onto an existing tab', async () => {
    const existing = terminal('tab-1', { workspaceId: 'workspace-a' })
    const { emit } = await setup([existing])

    emit({
      type: 'tab_list',
      tabs: [
        {
          tab_id: existing.paneId,
          pane_id: existing.activePaneId,
          workspace_id: 'workspace-b',
        },
      ],
      active_pane_id: existing.activePaneId,
    })

    expect(existing.workspaceId).toBe('workspace-b')
  })

  it('ignores updates for unknown tabs', async () => {
    const { persist, emit } = await setup([terminal('tab-1')])

    emit({ type: 'tab_workspace_updated', tab_id: 'missing', workspace_id: 'workspace-b' })

    expect(persist).not.toHaveBeenCalled()
  })

  it('clears terminal tab assignments when their workspace is deleted', async () => {
    const cleared = terminal('tab-a', { workspaceId: 'workspace-a' })
    const untouched = terminal('tab-b', { workspaceId: 'workspace-b' })
    const { workspaceState, persist, emit } = await setup([cleared, untouched])

    emit({ type: 'workspace_deleted', id: 'workspace-a' })

    expect(cleared.workspaceId).toBeUndefined()
    expect(untouched.workspaceId).toBe('workspace-b')
    expect(workspaceState.workspaces.value.map((w) => w.id)).toEqual(['workspace-b'])
    expect(workspaceState.activeWorkspaceId.value).toBeNull()
    expect(persist).toHaveBeenCalledOnce()
  })
})
