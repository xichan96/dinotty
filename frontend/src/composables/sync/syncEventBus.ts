import type { SyncServerMsg, SyncEvent, SyncMarkRead, SyncOpenFileViewer } from '../../types/protocol'
import type { SuggestionItem } from '../../types/generated'

/**
 * Module-level state shared by every `useSyncWebSocket` instance: the
 * subscription registries, the late-bound plugin-change bridge, the current
 * client id and the handshake bookkeeping. They live here rather than in the
 * composable because listeners register before a socket exists (event bridge,
 * notification presenter, monitor) and are called by whichever instance owns
 * the open socket.
 */

type SyncEventHandler = (e: SyncEvent) => void
const eventHandlers = new Set<SyncEventHandler>()
type NotificationHandler = (msg: SyncServerMsg) => void
const notifyHandlers = new Set<NotificationHandler>()
type SuggestionsHandler = (items: SuggestionItem[]) => void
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

// A tab_list may arrive before workspace_list. The empty-list auto-new-tab
// waits for workspace_list (or a short grace period) so the new tab is
// created with the right workspace attribution.
const PENDING_AUTO_NEW_TAB_MS = 3000
let workspaceListReceived = false
let pendingAutoNewTab = false
let pendingAutoNewTabTimer: ReturnType<typeof setTimeout> | null = null

function clearPendingAutoNewTabTimer() {
  if (pendingAutoNewTabTimer) {
    clearTimeout(pendingAutoNewTabTimer)
    pendingAutoNewTabTimer = null
  }
}

export function resetHandshakeState() {
  workspaceListReceived = false
  pendingAutoNewTab = false
  clearPendingAutoNewTabTimer()
}

export function isWorkspaceListReceived(): boolean {
  return workspaceListReceived
}

/**
 * Record that workspace_list arrived. Returns true when an empty tab_list had
 * queued an auto-new-tab while waiting — the caller then creates it.
 */
export function markWorkspaceListReceived(): boolean {
  workspaceListReceived = true
  if (!pendingAutoNewTab) return false
  pendingAutoNewTab = false
  clearPendingAutoNewTabTimer()
  return true
}

/** Queue the empty-tabs auto-new-tab until workspace_list (or the timeout). */
export function schedulePendingAutoNewTab(onFire: () => void): void {
  pendingAutoNewTab = true
  clearPendingAutoNewTabTimer()
  pendingAutoNewTabTimer = setTimeout(() => {
    if (pendingAutoNewTab) {
      pendingAutoNewTab = false
      pendingAutoNewTabTimer = null
      onFire()
    }
  }, PENDING_AUTO_NEW_TAB_MS)
}

export function setClientId(clientId: string | null): void {
  currentClientId = clientId
}

export function getClientId(): string | null {
  return currentClientId
}

export function setSendMarkRead(fn: ((payload: SyncMarkRead) => void) | null): void {
  sendMarkReadFn = fn
}

export function sendMarkRead(payload: SyncMarkRead): void {
  sendMarkReadFn?.(payload)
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

export function notifyPluginChanged(pluginId: string, change: string): void {
  pluginChangedHandler?.(pluginId, change)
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

export function emitEvent(e: SyncEvent): void {
  eventHandlers.forEach((h) => h(e))
}

export function emitNotification(msg: SyncServerMsg): void {
  notifyHandlers.forEach((h) => h(msg))
}

export function emitSuggestions(items: SuggestionItem[]): void {
  suggestionsHandlers.forEach((h) => h(items))
}

export function emitMonitorData(data: unknown): void {
  monitorDataHandlers.forEach((h) => h(data))
}

export function emitMonitorHistory(data: unknown[]): void {
  monitorHistoryHandlers.forEach((h) => h(data))
}

export function emitOpenFileViewer(msg: SyncOpenFileViewer): void {
  openFileViewerHandlers.forEach((h) => h(msg))
}
