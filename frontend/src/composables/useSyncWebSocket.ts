import { nextTick } from 'vue'
import { storeToRefs } from 'pinia'
import type {
  SyncServerMsg,
  SyncClientMsg,
  SyncEvent,
  SyncMarkRead,
  SyncOpenFileViewer,
} from '../types/protocol'
import type { Tab, TerminalTab } from '../types/pane'
import {
  getAllLeaves,
  findFirstLeaf,
  findLeaf,
  migrateTab,
  migratePreviewToLeaf,
  ensureSplitRoot,
  parsePaneLayout,
} from '../types/pane'
import {
  initializePaneMru,
  reconcilePaneMru,
  removePaneFromMru,
  touchPaneMru,
} from '../types/paneMru'
import { useSessionStore } from '../stores/sessionStore'
import { useUiStore } from '../stores/uiStore'
import { useDetachedWindowsStore } from '../stores/detachedWindowsStore'
import { getApiBase, wsUrl } from './apiBase'
import { isLocalActive } from './activeServer'
import { scopedKey } from './serverScope'
import { toActiveWorkspaceId, useWorkspaces } from './useWorkspaces'
import { apiCreatePluginTab } from './useTabApi'
import { clearFileWorkspaceState } from './useFileWorkspaceState'
import { markMcSnapshot, useMissionControlState } from './useMissionControlState'
import { pickSuccessorTab } from '../utils/tabSuccessor'
import { currentRevealNavGen, nextRevealNavGen } from '../utils/navGen'
import { workspaceIdFromPaneId } from '../utils/pluginPaneId'
import type TerminalPane from '../components/terminal/TerminalPane.vue'

type SyncEventHandler = (e: SyncEvent) => void
const eventHandlers = new Set<SyncEventHandler>()
type NotificationHandler = (msg: SyncServerMsg) => void
const notifyHandlers = new Set<NotificationHandler>()
type SuggestionsHandler = (items: Array<{ command: string; frequency: number }>) => void
const suggestionsHandlers = new Set<SuggestionsHandler>()
// The server sends monitor samples as untyped JSON. `useMonitor` owns the
// shape and is where the payload is read as `MonitorData`.
type MonitorDataHandler = (data: unknown) => void
const monitorDataHandlers = new Set<MonitorDataHandler>()
type MonitorHistoryHandler = (data: unknown[]) => void
const monitorHistoryHandlers = new Set<MonitorHistoryHandler>()
type OpenFileViewerHandler = (msg: SyncOpenFileViewer) => void
const openFileViewerHandlers = new Set<OpenFileViewerHandler>()
let currentClientId: string | null = null
let sendMarkReadFn: ((payload: SyncMarkRead) => void) | null = null
// Late-bound from useAppCore: usePluginLoader is a sibling in the module graph
// (plugin loader -> event bridge -> useSyncWebSocket), so a static import here
// would form a circular init that TDZ-crashes when useEventBridge registers its
// top-level onEvent handler.
let pluginChangedHandler: ((pluginId: string, change: string) => void) | null = null
let workspaceListReceived = false
let pendingAutoNewTab = false
let pendingAutoNewTabTimer: ReturnType<typeof setTimeout> | null = null

function resetHandshakeState() {
  workspaceListReceived = false
  pendingAutoNewTab = false
  if (pendingAutoNewTabTimer) {
    clearTimeout(pendingAutoNewTabTimer)
    pendingAutoNewTabTimer = null
  }
}

export function onEvent(handler: SyncEventHandler): () => void {
  eventHandlers.add(handler)
  return () => {
    eventHandlers.delete(handler)
  }
}

export function onNotification(handler: NotificationHandler): () => void {
  notifyHandlers.add(handler)
  return () => {
    notifyHandlers.delete(handler)
  }
}

export function setPluginChangedHandler(
  handler: ((pluginId: string, change: string) => void) | null
): void {
  pluginChangedHandler = handler
}

export function onSuggestions(handler: SuggestionsHandler): () => void {
  suggestionsHandlers.add(handler)
  return () => {
    suggestionsHandlers.delete(handler)
  }
}

export function onMonitorData(handler: MonitorDataHandler): () => void {
  monitorDataHandlers.add(handler)
  return () => {
    monitorDataHandlers.delete(handler)
  }
}

export function onMonitorHistory(handler: MonitorHistoryHandler): () => void {
  monitorHistoryHandlers.add(handler)
  return () => {
    monitorHistoryHandlers.delete(handler)
  }
}

/**
 * Subscribe to `open_file_viewer` requests. Registration only - the caller
 * decides whether that means a native window, an overlay, or nothing.
 */
export function onOpenFileViewer(handler: OpenFileViewerHandler): () => void {
  openFileViewerHandlers.add(handler)
  return () => {
    openFileViewerHandlers.delete(handler)
  }
}

export function getClientId(): string | null {
  return currentClientId
}

export function sendMarkRead(payload: SyncMarkRead): void {
  sendMarkReadFn?.(payload)
}

/**
 * Single-tab detached-window mode.
 *
 * A detached window is a second view of exactly one tab. It must not drive
 * global activation, and it must not adopt the server's whole tab list: the
 * main window owns that selection. Setting this option makes `useSyncWebSocket`
 * track only `tabId` and report its disappearance through `onTabClosed`.
 */
export interface DetachedSyncOptions {
  tabId: string
  onTabClosed?: (tabId: string) => void
}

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

  sendMarkReadFn = (payload: SyncMarkRead) => sendSync(payload)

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
  let onSshAuthPrompt:
    ((paneId: string, prompts: Array<{ prompt: string; echo: boolean }>) => void) | null = null

  function setSshAuthPromptHandler(
    handler: (paneId: string, prompts: Array<{ prompt: string; echo: boolean }>) => void
  ) {
    onSshAuthPrompt = handler
  }

  function sendSshAuthResponse(paneId: string, responses: string[]) {
    sendSync({ type: 'ssh_auth_response', pane_id: paneId, responses })
  }

  /**
   * Saved tabs for the active server. Scoped per server so a switch does not
   * resurrect the previous server's panes. On the local server, fall back to
   * the pre-namespacing key so upgrading users don't lose their tabs.
   */
  function readSavedTabs(): any[] {
    try {
      const raw = localStorage.getItem(scopedKey('dinotty_tabs'))
      if (raw) return JSON.parse(raw)?.tabs ?? []
    } catch {
      /* fall through to the legacy key */
    }
    if (!isLocalActive()) return []
    try {
      const raw = localStorage.getItem('dinotty_tabs')
      if (!raw) return []
      return JSON.parse(raw)?.tabs ?? []
    } catch {
      return []
    }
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
        // Detached window: only this tab exists here. `tab_list` is
        // authoritative for liveness — its absence means the tab was closed
        // while we were reconnecting.
        if (detached) {
          const info = msg.tabs.find((candidate) => candidate.tab_id === detached.tabId)
          if (!info) {
            detached.onTabClosed?.(detached.tabId)
            return
          }
          let current = tabs.value.find(
            (candidate): candidate is TerminalTab =>
              candidate.type === 'terminal' && candidate.paneId === detached.tabId
          )
          if (!current) {
            const layout = ensureSplitRoot(
              parsePaneLayout(info.layout) ?? {
                type: 'leaf',
                paneId: info.pane_id,
                title: 'Terminal',
                ratio: 1,
                zoomed: false,
              }
            )
            const preferredPaneId =
              info.active_pane_id && findLeaf(layout, info.active_pane_id)
                ? info.active_pane_id
                : findFirstLeaf(layout).paneId
            current = {
              type: 'terminal',
              paneId: info.tab_id,
              layout,
              activePaneId: preferredPaneId,
              paneMru: initializePaneMru(
                getAllLeaves(layout).map((leaf) => leaf.paneId),
                preferredPaneId
              ),
              broadcastMode: false,
              broadcastActivity: 0,
              cwd: info.cwd,
              connectionId: info.connection_id,
              workspaceId: info.workspace_id ?? undefined,
            }
            tabs.value.push(current)
          } else {
            if (info.workspace_id !== undefined) {
              // `null` is authoritative for an unassigned tab and must clear it.
              current.workspaceId = info.workspace_id ?? undefined
            }
            // Reconnect snapshot: adopt split/close changes made by other
            // clients while this window was offline. Only replace the layout
            // when the leaf set changed — ratios and locally decorated fields
            // (shell_type) stay local to avoid churn on every reconnect.
            const incoming = parsePaneLayout(info.layout)
            if (incoming) {
              const serverLayout = ensureSplitRoot(incoming)
              const localIds = getAllLeaves(current.layout)
                .map((leaf) => leaf.paneId)
                .sort()
              const serverLeaves = getAllLeaves(serverLayout)
              const serverIds = serverLeaves.map((leaf) => leaf.paneId).sort()
              const leavesChanged =
                localIds.length !== serverIds.length ||
                localIds.some((id, index) => id !== serverIds[index])
              if (leavesChanged) {
                current.layout = serverLayout
                const preferred =
                  info.active_pane_id && findLeaf(serverLayout, info.active_pane_id)
                    ? info.active_pane_id
                    : findFirstLeaf(serverLayout).paneId
                current.activePaneId = preferred
                current.paneMru = initializePaneMru(
                  serverLeaves.map((leaf) => leaf.paneId),
                  preferred
                )
                nextTick(() => focusActive())
              }
            }
          }
          return
        }

        const localLeafIds = new Set<string>()
        const localTabIds = new Set<string>()
        for (const t of tabs.value) {
          if (t.type === 'terminal') {
            localTabIds.add(t.paneId)
            for (const leaf of getAllLeaves(t.layout)) {
              localLeafIds.add(leaf.paneId)
            }
          }
        }

        for (const tab of msg.tabs) {
          const existingTab = tabs.value.find((candidate) => {
            if (candidate.type !== 'terminal') return false
            return candidate.paneId === tab.tab_id || !!findLeaf(candidate.layout, tab.pane_id)
          }) as TerminalTab | undefined
          if (existingTab) {
            if (tab.workspace_id) {
              existingTab.workspaceId = tab.workspace_id
            } else if (tab.workspace_id === null) {
              // Explicit null means the server holds no assignment: drop a
              // stale local id. An omitted field (older payloads) means
              // "unchanged" and must not clear it.
              existingTab.workspaceId = undefined
            }
          }
          if (
            !localLeafIds.has(tab.pane_id) &&
            !localTabIds.has(tab.pane_id) &&
            !localTabIds.has(tab.tab_id)
          ) {
            const serverLayout = parsePaneLayout(tab.layout)
            // Always look up the saved entry so we can restore fields the
            // backend does not track (workspaceId, customTitle, preview
            // state). The server layout still takes precedence for the
            // layout itself when present.
            const saved = getSavedTab(tab.pane_id)
            const migratedRaw = saved ? migrateTab(saved) : null
            const migrated = migratedRaw ? migratePreviewToLeaf(migratedRaw) : null
            tabs.value.push({
              type: 'terminal',
              paneId: tab.tab_id,
              layout: ensureSplitRoot(
                serverLayout ??
                  migrated?.layout ?? {
                    type: 'leaf',
                    paneId: tab.pane_id,
                    title: 'Terminal',
                    ratio: 1,
                    zoomed: false,
                  }
              ),
              activePaneId: tab.active_pane_id ?? migrated?.activePaneId ?? tab.pane_id,
              paneMru: initializePaneMru(
                getAllLeaves(
                  ensureSplitRoot(
                    serverLayout ??
                      migrated?.layout ?? {
                        type: 'leaf',
                        paneId: tab.pane_id,
                        title: 'Terminal',
                        ratio: 1,
                        zoomed: false,
                      }
                  )
                ).map((leaf) => leaf.paneId),
                tab.active_pane_id ?? migrated?.activePaneId ?? tab.pane_id
              ),
              broadcastMode: false,
              broadcastActivity: 0,
              customTitle: migrated?.customTitle,
              cwd: tab.cwd,
              connectionId: tab.connection_id,
              workspaceId:
                tab.workspace_id === null
                  ? workspaceIdFromPaneId(tab.tab_id)
                  : (tab.workspace_id ??
                    migrated?.workspaceId ??
                    workspaceIdFromPaneId(tab.tab_id)),
            })
          }
        }

        // Migrate legacy plugin tabs from localStorage: convert to TerminalTab
        // with a plugin leaf and register with the backend so they gain a
        // `tab_layouts` entry (required for Mode A drag-and-drop merge).
        for (const st of readSavedTabs()) {
          if (st.type !== 'plugin') continue
          if (tabs.value.some((t) => t.paneId === st.paneId)) continue
          const migrated = migrateTab(st)
          tabs.value.push(migrated)
          // Fire-and-forget: the backend `insert_tab` is idempotent, so
          // re-registering an already-tracked plugin tab is a no-op.
          void apiCreatePluginTab(st.pluginId, {
            title: st.title ?? st.pluginId,
            tabId: st.paneId,
          }).catch((e) => console.warn('[sync] plugin tab register failed:', e))
        }

        // Remove terminal tabs whose leaf paneIds are no longer on the server
        const serverTabIds = new Set(msg.tabs.map((t) => t.tab_id))
        const serverLeafIds = new Set(
          msg.tabs.flatMap((t) => {
            const layout = parsePaneLayout(t.layout)
            return layout ? getAllLeaves(layout).map((l) => l.paneId) : []
          })
        )
        pruneStaleEntries()
        tabs.value = tabs.value.filter((t) => {
          if (t.type === 'plugin') return true
          // Protect recently-created tabs from being pruned (race with REST response)
          if (recentlyCreated.has(t.paneId)) return true
          return (
            serverTabIds.has(t.paneId) ||
            getAllLeaves(t.layout).some((l) => serverLeafIds.has(l.paneId))
          )
        })

        if (msg.active_pane_id) {
          const cur = tabs.value.find((t) => t.paneId === activePaneId.value)
          if (!cur || cur.type !== 'plugin') {
            const targetTab = tabs.value.find((t) => {
              if (t.type !== 'terminal') return false
              return !!findLeaf(t.layout, msg.active_pane_id!)
            }) as TerminalTab | undefined
            if (targetTab) {
              const remoteActivePaneId = msg.active_pane_id
              await withSuppressed(async () => {
                targetTab.activePaneId = remoteActivePaneId
                activePaneId.value = targetTab.paneId
              })
            }
          }
        }

        if (msg.tabs.length === 0 && tabs.value.length === 0) {
          if (workspaceListReceived) {
            newTab()
          } else {
            pendingAutoNewTab = true
            if (pendingAutoNewTabTimer) clearTimeout(pendingAutoNewTabTimer)
            pendingAutoNewTabTimer = setTimeout(() => {
              if (pendingAutoNewTab) {
                pendingAutoNewTab = false
                pendingAutoNewTabTimer = null
                newTab()
              }
            }, 3000)
          }
        }

        if (!activePaneId.value || !tabs.value.some((t) => t.paneId === activePaneId.value)) {
          if (tabs.value.length > 0) {
            activePaneId.value = tabs.value[0].paneId
          }
        }

        persist()
        nextTick(() => focusActive())
      } else if (msg.type === 'tab_created') {
        // A detached window only ever renders its own tab.
        if (detached) return
        const existing = tabs.value.find((t) => {
          if (t.type !== 'terminal') return false
          return t.paneId === msg.tab_id || !!findLeaf(t.layout, msg.pane_id)
        })
        if (existing) {
          // Update cwd if sync message has it and existing tab doesn't
          if (msg.cwd && existing.type === 'terminal' && !existing.cwd) {
            existing.cwd = msg.cwd
          }
          // Update connectionId if sync message has it and existing tab doesn't
          if (msg.connection_id && existing.type === 'terminal' && !existing.connectionId) {
            existing.connectionId = msg.connection_id
          }
          let workspaceRepaired = false
          if (
            msg.workspace_id &&
            existing.type === 'terminal' &&
            existing.workspaceId !== msg.workspace_id
          ) {
            existing.workspaceId = msg.workspace_id
            workspaceRepaired = true
          }
          const decodedWorkspaceId = workspaceIdFromPaneId(msg.tab_id)
          if (existing.type === 'terminal' && !existing.workspaceId && decodedWorkspaceId) {
            existing.workspaceId = decodedWorkspaceId
            workspaceRepaired = true
          }
          if (workspaceRepaired) persist()
        }
        if (!existing) {
          const layout = ensureSplitRoot(
            parsePaneLayout(msg.layout) ?? {
              type: 'leaf',
              paneId: msg.pane_id,
              title: 'Terminal',
              ratio: 1,
              zoomed: false,
            }
          )
          tabs.value.push({
            type: 'terminal',
            paneId: msg.tab_id,
            layout,
            activePaneId: msg.pane_id,
            paneMru: [msg.pane_id],
            broadcastMode: false,
            broadcastActivity: 0,
            cwd: msg.cwd ?? undefined,
            connectionId: msg.connection_id,
            workspaceId: msg.workspace_id ?? workspaceIdFromPaneId(msg.tab_id),
          })
          markRecentlyCreated(msg.tab_id)
          activePaneId.value = msg.tab_id
          persist()
          nextTick(() => focusActive())
        }
      } else if (msg.type === 'tab_closed') {
        // The window exists to show one tab; the tab is gone, so ask the shell
        // to close the window rather than rotating to a sibling tab.
        if (detached) {
          if (msg.pane_id === detached.tabId) detached.onTabClosed?.(detached.tabId)
          return
        }
        // A tab closed from any client also ends its detached window (the
        // window closes itself); stop hiding the id and let the tab be pruned.
        detachedWindows.handleClosed(msg.pane_id)
        // Match by tab paneId only. The backend always broadcasts
        // `tab_closed` with the tab's paneId (a.k.a. tab_id), never a leaf
        // paneId. A previous fallback that searched layouts by leaf paneId
        // was liable to remove the wrong tab after a Mode A merge: the src
        // plugin tab's paneId equals its leaf paneId, so once the plugin leaf
        // was inserted into the dst tab the fallback would find and destroy
        // the dst tab.
        const tabIdx = tabs.value.findIndex(
          (t) => t.type === 'terminal' && t.paneId === msg.pane_id
        )
        if (tabIdx !== -1) {
          const tab = tabs.value[tabIdx] as TerminalTab
          const closedWorkspaceId = workspaceIdOfTab(tab)
          const workspaceIdxBefore = tabs.value
            .slice(0, tabIdx)
            .filter((candidate) => workspaceIdOfTab(candidate) === closedWorkspaceId).length
          for (const leaf of getAllLeaves(tab.layout)) {
            delete termRefs[leaf.paneId]
            clearFileWorkspaceState(leaf.paneId)
          }
          tabs.value.splice(tabIdx, 1)
          if (tabs.value.length === 0) {
            newTab()
          } else if (activePaneId.value === tab.paneId) {
            let successor = pickSuccessorTab(
              tabs.value,
              closedWorkspaceId,
              workspaceIdxBefore,
              tabIdx,
              workspaceIdOfTab
            )
            const gen = nextRevealNavGen()
            const successorWorkspaceId = successor ? workspaceIdOfTab(successor) : null
            if (successor && successorWorkspaceId !== activeWorkspaceId.value) {
              let workspaceCommitted = false
              try {
                workspaceCommitted = await activateWorkspace(successorWorkspaceId)
              } catch {
                // Keep the current workspace and select one of its remaining tabs below.
              }
              if (!workspaceCommitted || gen !== currentRevealNavGen()) {
                successor =
                  tabs.value.find(
                    (candidate) => workspaceIdOfTab(candidate) === activeWorkspaceId.value
                  ) ?? tabs.value[Math.min(tabIdx, tabs.value.length - 1)]
                const fallbackWorkspaceId = successor ? workspaceIdOfTab(successor) : null
                if (successor && fallbackWorkspaceId !== activeWorkspaceId.value) {
                  try {
                    await activateWorkspace(fallbackWorkspaceId)
                  } catch {
                    // Keep the positional fallback selected if its workspace hop also fails.
                  }
                }
              }
            } else {
              cancelPendingWorkspaceActivation()
            }
            if (gen === currentRevealNavGen()) {
              activePaneId.value = successor?.paneId ?? null
            }
            persist()
            nextTick(() => focusActive())
          }
        }
      } else if (msg.type === 'tab_activated') {
        // Global activation is a main-window concern. Mirroring it here would
        // steal focus between the window's panes (and, on tab_list, point the
        // local store at a tab this window does not render).
        if (detached) return
        const cur = tabs.value.find((t) => t.paneId === activePaneId.value)
        if (!cur || cur.type !== 'plugin') {
          const targetTab = tabs.value.find((t) => {
            if (t.type !== 'terminal') return false
            return !!findLeaf(t.layout, msg.pane_id)
          }) as TerminalTab | undefined
          if (targetTab) {
            await withSuppressed(async () => {
              targetTab.paneMru = touchPaneMru(targetTab.paneMru, msg.pane_id)
              targetTab.activePaneId = msg.pane_id
              activePaneId.value = targetTab.paneId
            })
          }
        }
      } else if (msg.type === 'tab_renamed') {
        const targetTab = tabs.value.find((t) => t.paneId === msg.tab_id)
        if (targetTab) {
          ;(targetTab as TerminalTab).customTitle = msg.title
        }
      } else if (msg.type === 'tab_workspace_updated') {
        // Authoritative mirror: the broadcast includes the sender. `null`
        // clears the explicit assignment so derived attribution takes over.
        const targetTab = tabs.value.find((t) => t.paneId === msg.tab_id)
        if (targetTab) {
          targetTab.workspaceId = msg.workspace_id ?? undefined
          persist()
        }
      } else if (msg.type === 'tab_reordered') {
        if (detached) return
        // Apply the server's canonical order to the tabs we have. Tabs not in
        // the list (e.g. local-only plugin tabs) keep their slots; only the
        // listed tabs are rearranged into the given sequence. withSuppressed
        // guards against re-broadcasting while the local array is being moved.
        const orderSet = new Set(msg.tab_ids)
        const listed = msg.tab_ids
          .map((id) => tabs.value.find((t) => t.paneId === id))
          .filter((t): t is Tab => !!t)
        if (listed.length === 0) return
        await withSuppressed(async () => {
          let k = 0
          tabs.value = tabs.value.map((t) => (orderSet.has(t.paneId) ? listed[k++]! : t))
        })
        persist()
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
        // Two-pass match: prefer paneId, fall back to leaf overlap only if no
        // paneId match. A single-pass `find()` with OR-ed conditions can pick
        // the wrong tab during Mode A merge: after the src tab's leaves are
        // spliced into dst, src also matches the leaf-overlap check. If src
        // is iterated first, it gets selected as `targetTab`, and the filter
        // below then removes dst (its leaves are now in src). When
        // `TabClosed(src)` arrives next, src is also removed - both tabs
        // vanish. Prioritizing paneId match avoids this.
        // The layout is untyped JSON until it passes this check; a malformed
        // one is dropped here instead of throwing inside a tree walk.
        const incoming = parsePaneLayout(msg.layout)
        if (!incoming) {
          console.warn('[sync] ignoring layout_updated with a malformed layout:', msg.pane_id)
          return
        }
        const incomingLeafIds = getAllLeaves(incoming).map((l) => l.paneId)
        let targetTab = tabs.value.find(
          (t): t is TerminalTab => t.type === 'terminal' && t.paneId === msg.pane_id
        )
        if (!targetTab) {
          targetTab = tabs.value.find((t): t is TerminalTab => {
            if (t.type !== 'terminal') return false
            const localLeafIds = getAllLeaves(t.layout).map((l) => l.paneId)
            return incomingLeafIds.some((id: string) => localLeafIds.includes(id))
          })
        }
        if (targetTab) {
          const localLeafIds = getAllLeaves(targetTab.layout).map((l) => l.paneId)
          const sameLeaves =
            incomingLeafIds.length === localLeafIds.length &&
            incomingLeafIds.every((id: string) => localLeafIds.includes(id))
          const removedPaneIds = localLeafIds.filter((id) => !incomingLeafIds.includes(id))
          const previousActivePaneId = targetTab.activePaneId
          const activePaneWasRemoved = removedPaneIds.includes(previousActivePaneId)
          // `targetTab` is a `let`; capture the narrowed value so the async
          // region body does not widen it back to `TerminalTab | undefined`.
          const tt = targetTab

          await withSuppressed(async () => {
            if (!sameLeaves) {
              tt.layout = ensureSplitRoot(incoming)
            }
            for (const removedPaneId of removedPaneIds) {
              tt.paneMru = removePaneFromMru(tt.paneMru, removedPaneId).paneMru
            }
            tt.paneMru = reconcilePaneMru(tt.paneMru, incomingLeafIds, previousActivePaneId)
            if (activePaneWasRemoved) {
              tt.activePaneId = tt.paneMru[0] ?? msg.active_pane_id
            } else if (incomingLeafIds.includes(msg.active_pane_id)) {
              tt.activePaneId = msg.active_pane_id
              tt.paneMru = touchPaneMru(tt.paneMru, msg.active_pane_id)
            } else {
              tt.activePaneId = previousActivePaneId
            }
          })

          if (activePaneWasRemoved && targetTab.activePaneId !== msg.active_pane_id) {
            sendLayoutSync(targetTab.paneId, targetTab.layout, targetTab.activePaneId, {
              activate: !detached,
            })
          }

          const updatedLeafIds = new Set(getAllLeaves(targetTab.layout).map((l) => l.paneId))
          tabs.value = tabs.value.filter((t) => {
            if (t.type !== 'terminal') return true
            if (t.paneId === targetTab.paneId) return true
            const leaves = getAllLeaves(t.layout)
            return !leaves.every((l) => updatedLeafIds.has(l.paneId))
          })

          persist()
          nextTick(() => {
            getAllLeaves(targetTab.layout).forEach((l) => termRefs[l.paneId]?.fit())
            if (activePaneId.value === targetTab.paneId) {
              focusActive()
            }
          })
        }
      } else if (msg.type === 'plugin_changed') {
        pluginChangedHandler?.(msg.plugin_id, msg.change)
      } else if (msg.type === 'ssh_auth_prompt') {
        // SSH keyboard-interactive auth prompt from backend
        // Emit event for the SSH auth dialog to handle
        onSshAuthPrompt?.(msg.pane_id, msg.prompts)
      } else if (msg.type === 'workspace_list') {
        workspaces.value = msg.workspaces
        activeWorkspaceId.value = toActiveWorkspaceId(msg.active_workspace_id)
        workspaceListReceived = true
        if (pendingAutoNewTab) {
          pendingAutoNewTab = false
          if (pendingAutoNewTabTimer) {
            clearTimeout(pendingAutoNewTabTimer)
            pendingAutoNewTabTimer = null
          }
          newTab()
        }
      } else if (msg.type === 'workspace_created') {
        if (!workspaces.value.find((w) => w.id === msg.workspace.id)) {
          workspaces.value.push(msg.workspace)
        }
      } else if (msg.type === 'workspace_updated') {
        const idx = workspaces.value.findIndex((w) => w.id === msg.workspace.id)
        if (idx >= 0) workspaces.value[idx] = msg.workspace
      } else if (msg.type === 'workspace_deleted') {
        workspaces.value = workspaces.value.filter((w) => w.id !== msg.id)
        if (activeWorkspaceId.value === msg.id) {
          activeWorkspaceId.value = null
        }
        // Fallback for clients that missed the per-tab clears: drop explicit
        // assignments (terminal and plugin tabs alike) pointing at the deleted
        // workspace so they fall back to derived attribution.
        let cleared = false
        for (const tab of tabs.value) {
          if (tab.workspaceId === msg.id) {
            tab.workspaceId = undefined
            cleared = true
          }
        }
        if (cleared) persist()
      } else if (msg.type === 'workspace_activated') {
        if (detached) return
        activeWorkspaceId.value = toActiveWorkspaceId(msg.id)
      } else if (msg.type === 'workspace_reordered') {
        for (let i = 0; i < msg.ids.length; i++) {
          const ws = workspaces.value.find((w) => w.id === msg.ids[i])
          if (ws) ws.order = i
        }
        workspaces.value.sort((a, b) => a.order - b.order)
      } else if (msg.type === 'sync_hello') {
        currentClientId = msg.client_id
        resetHandshakeState()
      } else if (msg.type === 'event') {
        eventHandlers.forEach((h) => h(msg))
      } else if (msg.type === 'suggestions') {
        suggestionsHandlers.forEach((h) => h(msg.items))
      } else if (msg.type === 'monitor_data') {
        monitorDataHandlers.forEach((h) => h(msg.data))
      } else if (msg.type === 'monitor_history') {
        monitorHistoryHandlers.forEach((h) => h(msg.data))
      } else if (msg.type === 'open_file_viewer') {
        openFileViewerHandlers.forEach((h) => h(msg))
      } else if (
        msg.type === 'bell' ||
        msg.type === 'notify' ||
        msg.type === 'state_delta' ||
        msg.type === 'snapshot' ||
        msg.type === 'mark_read_result' ||
        msg.type === 'resync_required'
      ) {
        notifyHandlers.forEach((h) => h(msg))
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
