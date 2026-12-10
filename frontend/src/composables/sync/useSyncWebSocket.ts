import { storeToRefs } from 'pinia'
import type { SyncServerMsg, SyncClientMsg, SyncMarkRead } from '../../types/protocol'
import type { SshAuthPrompt } from '../../types/generated'
import type { Tab } from '../../types/pane'
import { getAllLeaves } from '../../types/pane'
import { useSessionStore } from '../../stores/sessionStore'
import { useUiStore } from '../../stores/uiStore'
import { useDetachedWindowsStore } from '../../stores/detachedWindowsStore'
import { getApiBase, wsUrl } from '../shared/apiBase'
import { loadPersistedTabs } from '../layout/tabsStorage'
import { toActiveWorkspaceId, useWorkspaces } from '../workspace/useWorkspaces'
import { markMcSnapshot, useMissionControlState } from '../layout/useMissionControlState'
import { workspaceIdFromPaneId } from '../../utils/pluginPaneId'
import type TerminalPane from '../../components/terminal/TerminalPane.vue'
import {
  emitEvent,
  emitMonitorData,
  emitMonitorHistory,
  emitNotification,
  emitOpenFileViewer,
  emitSuggestions,
  notifyPluginChanged,
  resetHandshakeState,
  setClientId,
  setSendMarkRead,
} from './syncEventBus'
import type { DetachedSyncOptions, SyncContext } from './syncContext'
import {
  applyTabList,
  applyTabCreated,
  applyTabClosed,
  applyTabActivated,
  applyTabRenamed,
  applyTabWorkspaceUpdated,
  applyTabReordered,
  applyLayoutUpdated,
} from './syncTabMessages'
import {
  applyWorkspaceList,
  applyWorkspaceCreated,
  applyWorkspaceUpdated,
  applyWorkspaceDeleted,
  applyWorkspaceActivated,
  applyWorkspaceReordered,
} from './syncWorkspaceMessages'

// Subscription entry points and the client/mark-read surface live in the
// module-level bus so callers can register before any socket exists. They are
// re-exported here to keep this module the public import path.
export {
  getClientId,
  onEvent,
  onMonitorData,
  onMonitorHistory,
  onNotification,
  onOpenFileViewer,
  onSuggestions,
  sendMarkRead,
  setPluginChangedHandler,
} from './syncEventBus'
export type { DetachedSyncOptions } from './syncContext'

export function useSyncWebSocket(opts: {
  termRefs: Record<string, InstanceType<typeof TerminalPane>>
  persist: () => void
  focusActive: () => void
  newTab: () => Promise<void>
  detached?: DetachedSyncOptions
}) {
  const { termRefs, persist, focusActive, newTab, detached } = opts
  const session = useSessionStore()
  const detachedWindows = useDetachedWindowsStore()
  const { tabs, activePaneId } = storeToRefs(session)
  const ui = useUiStore()
  const { syncConnected } = storeToRefs(ui)
  const {
    workspaces,
    activeWorkspaceId,
    activateWorkspace,
    cancelPendingWorkspaceActivation,
    matchWorkspace,
  } = useWorkspaces()
  const mcState = useMissionControlState()

  function workspaceIdOfTab(tab: Tab): string | null {
    if (tab.type === 'plugin') {
      return toActiveWorkspaceId(tab.workspaceId ?? workspaceIdFromPaneId(tab.paneId))
    }
    return toActiveWorkspaceId(
      matchWorkspace(
        tab.cwd ?? '',
        tab.connectionId,
        tab.workspaceId ?? workspaceIdFromPaneId(tab.paneId)
      )?.id ?? null
    )
  }

  let syncWs: WebSocket | null = null
  // Suppression is a counter, not a boolean: a region may nest or run async
  // work, and an exception on any exit path must not leave the flag stuck.
  let suppressDepth = 0
  let syncReconnectDelay = 1000
  // `onclose` auto-reconnects. An intentional `closeWs()` (server switch, logout)
  // would otherwise race that timer back to the server we just left, so the
  // close is flagged and `onclose` honours it by staying down.
  let intentionalClose = false

  // Grace period: tabs created within the last 5s are protected from tab_list pruning.
  // This prevents a race where tab_list arrives before the REST-driven tab_created.
  const recentlyCreated = new Map<string, number>()
  const GRACE_MS = 5000

  function markRecentlyCreated(tabId: string) {
    recentlyCreated.set(tabId, Date.now())
  }

  function pruneStaleEntries() {
    const now = Date.now()
    for (const [id, ts] of recentlyCreated) {
      if (now - ts > GRACE_MS) recentlyCreated.delete(id)
    }
  }

  function sendSync(msg: SyncClientMsg) {
    if (suppressDepth > 0) return
    if (syncWs && syncWs.readyState === WebSocket.OPEN) {
      syncWs.send(JSON.stringify(msg))
    }
  }

  // Runs fn with sync sends suppressed, restoring the counter even when fn
  // throws or its promise rejects after an await.
  async function withSuppressed<T>(fn: () => T | Promise<T>): Promise<T> {
    suppressDepth++
    try {
      return await fn()
    } finally {
      suppressDepth--
    }
  }

  setSendMarkRead((payload: SyncMarkRead) => sendSync(payload))

  function sendLayoutSync(
    tabPaneId: string,
    layout: any,
    activePaneIdVal: string,
    opts: { activate?: boolean } = {}
  ) {
    // Only send `activate` when suppressing global activation, so the main
    // window's wire payload stays identical to older builds.
    sendSync({
      type: 'update_layout',
      pane_id: tabPaneId,
      layout,
      active_pane_id: activePaneIdVal,
      ...(opts.activate === false ? { activate: false } : {}),
    })
  }

  // SSH keyboard-interactive auth callback
  let onSshAuthPrompt: ((paneId: string, prompts: SshAuthPrompt[]) => void) | null = null

  function setSshAuthPromptHandler(handler: (paneId: string, prompts: SshAuthPrompt[]) => void) {
    onSshAuthPrompt = handler
  }

  function sendSshAuthResponse(paneId: string, responses: string[]) {
    sendSync({ type: 'ssh_auth_response', pane_id: paneId, responses })
  }

  /**
   * Saved tabs for the active server. Scoping and the one-time schema/
   * namespacing migration live in `tabsStorage`; this read path is plain.
   */
  function readSavedTabs(): any[] {
    return loadPersistedTabs()
  }

  function getSavedTab(paneId: string): any {
    try {
      const savedTabs = readSavedTabs()
      const direct = savedTabs?.find((t: any) => t.paneId === paneId)
      if (direct) return direct
      return (
        savedTabs?.find((t: any) => {
          if (!t.layout) return false
          const leaves = getAllLeaves(t.layout)
          return leaves.some((l: any) => l.paneId === paneId)
        }) ?? null
      )
    } catch {
      return null
    }
  }

  const ctx: SyncContext = {
    tabs,
    activePaneId,
    detached,
    termRefs,
    persist,
    focusActive,
    newTab,
    detachedWindows,
    workspaces,
    activeWorkspaceId,
    activateWorkspace,
    cancelPendingWorkspaceActivation,
    workspaceIdOfTab,
    withSuppressed,
    sendLayoutSync,
    markRecentlyCreated,
    recentlyCreated,
    pruneStaleEntries,
    readSavedTabs,
    getSavedTab,
  }

  async function connectSyncWS() {
    // Tauri's origin is async; `wsUrl()` is synchronous. Priming `getApiBase()`
    // here (it is a no-op in the browser) is what makes that call correct —
    // see the contract on `wsUrl` in `apiBase.ts`.
    await getApiBase()
    // Detached single-tab windows are sync clients too, but the server must
    // not count them as a UI that can present a viewer.
    const url = wsUrl(detached ? '/ws/sync?role=detached' : '/ws/sync')
    intentionalClose = false
    syncWs = new WebSocket(url)

    syncWs.onopen = () => {
      console.log('[sync] connected')
      syncConnected.value = true
      syncReconnectDelay = 1000
    }

    async function handleMsg(e: { data: string }) {
      let msg: SyncServerMsg
      try {
        msg = JSON.parse(e.data)
      } catch {
        return
      }

      if (msg.type === 'tab_list') {
        await applyTabList(ctx, msg)
      } else if (msg.type === 'tab_created') {
        applyTabCreated(ctx, msg)
      } else if (msg.type === 'tab_closed') {
        await applyTabClosed(ctx, msg)
      } else if (msg.type === 'tab_activated') {
        await applyTabActivated(ctx, msg)
      } else if (msg.type === 'tab_renamed') {
        applyTabRenamed(ctx, msg)
      } else if (msg.type === 'tab_workspace_updated') {
        applyTabWorkspaceUpdated(ctx, msg)
      } else if (msg.type === 'tab_reordered') {
        await applyTabReordered(ctx, msg)
      } else if (msg.type === 'mission_control_toggled') {
        // Backend flipped MC open/close. Update local mirror only - never
        // re-send (the broadcast includes the sender; echo is expected).
        mcState.open = msg.open
        if (msg.selected_workspace_id !== undefined) {
          mcState.selectedWorkspaceId = msg.selected_workspace_id ?? null
        }
        if (msg.selected_tab_id !== undefined) {
          mcState.selectedTabId = msg.selected_tab_id ?? null
        }
      } else if (msg.type === 'selection_changed') {
        if (msg.selected_workspace_id !== undefined) {
          mcState.selectedWorkspaceId = msg.selected_workspace_id ?? null
        }
        if (msg.selected_tab_id !== undefined) {
          mcState.selectedTabId = msg.selected_tab_id ?? null
        }
        mcState.selectedTabTitle = msg.tab_title ?? null
      } else if (msg.type === 'mc_snapshot') {
        mcState.open = msg.open
        mcState.selectedWorkspaceId = msg.selected_workspace_id ?? null
        mcState.selectedTabId = msg.selected_tab_id ?? null
        mcState.selectedTabTitle = null
        // This is the server's own answer, sent as the socket opens - the point
        // at which the mirror stops being a leftover from the previous server.
        markMcSnapshot()
      } else if (msg.type === 'layout_updated') {
        await applyLayoutUpdated(ctx, msg)
      } else if (msg.type === 'plugin_changed') {
        notifyPluginChanged(msg.plugin_id, msg.change)
      } else if (msg.type === 'ssh_auth_prompt') {
        // SSH keyboard-interactive auth prompt from backend
        // Emit event for the SSH auth dialog to handle
        onSshAuthPrompt?.(msg.pane_id, msg.prompts)
      } else if (msg.type === 'workspace_list') {
        applyWorkspaceList(ctx, msg)
      } else if (msg.type === 'workspace_created') {
        applyWorkspaceCreated(ctx, msg)
      } else if (msg.type === 'workspace_updated') {
        applyWorkspaceUpdated(ctx, msg)
      } else if (msg.type === 'workspace_deleted') {
        applyWorkspaceDeleted(ctx, msg)
      } else if (msg.type === 'workspace_activated') {
        applyWorkspaceActivated(ctx, msg)
      } else if (msg.type === 'workspace_reordered') {
        applyWorkspaceReordered(ctx, msg)
      } else if (msg.type === 'sync_hello') {
        setClientId(msg.client_id)
        resetHandshakeState()
      } else if (msg.type === 'event') {
        emitEvent(msg)
      } else if (msg.type === 'suggestions') {
        emitSuggestions(msg.items)
      } else if (msg.type === 'monitor_data') {
        emitMonitorData(msg.data)
      } else if (msg.type === 'monitor_history') {
        emitMonitorHistory(msg.data)
      } else if (msg.type === 'open_file_viewer') {
        emitOpenFileViewer(msg)
      } else if (
        msg.type === 'bell' ||
        msg.type === 'notify' ||
        msg.type === 'state_delta' ||
        msg.type === 'snapshot' ||
        msg.type === 'mark_read_result' ||
        msg.type === 'resync_required'
      ) {
        emitNotification(msg)
      }
    }

    syncWs.onmessage = (e) => {
      handleMsg(e).catch((err) => {
        console.error('[sync] message handler failed:', err)
      })
    }

    syncWs.onclose = (e) => {
      console.warn('[sync] disconnected', e.code, e.reason)
      resetHandshakeState()
      syncWs = null
      syncConnected.value = false
      if (intentionalClose) return
      setTimeout(connectSyncWS, syncReconnectDelay)
      syncReconnectDelay = Math.min(syncReconnectDelay * 2, 30000)
    }

    syncWs.onerror = (e) => {
      console.error('[sync] error', e)
    }
  }

  function closeWs() {
    intentionalClose = true
    if (syncWs) {
      syncWs.close()
      syncWs = null
    }
  }

  function isConnected(): boolean {
    return !!syncWs && syncWs.readyState === WebSocket.OPEN
  }

  return {
    sendSync,
    sendLayoutSync,
    connectSyncWS,
    closeWs,
    isConnected,
    markRecentlyCreated,
    setSshAuthPromptHandler,
    sendSshAuthResponse,
    get suppressSync() {
      return suppressDepth > 0
    },
  }
}
