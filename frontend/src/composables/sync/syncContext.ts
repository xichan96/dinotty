import type { Ref } from 'vue'
import type { Tab } from '../../types/pane'
import type { Workspace } from '../../types/workspace'
import type { useDetachedWindowsStore } from '../../stores/detachedWindowsStore'
import type TerminalPane from '../../components/terminal/TerminalPane.vue'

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

/**
 * Everything the sync message handlers touch, assembled once per
 * `useSyncWebSocket` instance. The handlers are split out by message family
 * (`syncTabMessages`, `syncWorkspaceMessages`) but stay plain functions over
 * this context, so they keep reading the same reactive refs and callbacks the
 * composable closes over.
 */
export interface SyncContext {
  tabs: Ref<Tab[]>
  activePaneId: Ref<string | null>
  detached?: DetachedSyncOptions
  termRefs: Record<string, InstanceType<typeof TerminalPane>>
  persist: () => void
  focusActive: () => void
  newTab: () => Promise<void>
  detachedWindows: ReturnType<typeof useDetachedWindowsStore>
  workspaces: Ref<Workspace[]>
  activeWorkspaceId: Ref<string | null>
  activateWorkspace: (id: string | null) => Promise<boolean>
  cancelPendingWorkspaceActivation: () => void
  workspaceIdOfTab: (tab: Tab) => string | null
  withSuppressed: <T>(fn: () => T | Promise<T>) => Promise<T>
  sendLayoutSync: (
    tabPaneId: string,
    layout: any,
    activePaneIdVal: string,
    opts?: { activate?: boolean }
  ) => void
  markRecentlyCreated: (tabId: string) => void
  recentlyCreated: Map<string, number>
  pruneStaleEntries: () => void
  readSavedTabs: () => any[]
  getSavedTab: (paneId: string) => any
}
