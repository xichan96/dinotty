import { type Ref, type ShallowRef, nextTick } from 'vue'
import type { Tab, TerminalTab } from '../../types/pane'
import {
  getAllLeaves,
  findLeaf,
  findFirstLeaf,
  ensureSplitRoot,
  parsePaneLayout,
} from '../../types/pane'
import type { Workspace } from '../../types/workspace'
import { nextRevealNavGen, currentRevealNavGen } from '../../utils/navGen'
import { isRenamingTabTitle } from '../../utils/renameFocusGuard'
import { pickSuccessorTab } from '../../utils/tabSuccessor'
import { isKbTypingLocked } from '../terminal/useTerminal'
import { clearFileWorkspaceState } from '../workspace/useFileWorkspaceState'
import { invalidatePluginPreview } from '../workspace/useTabPreview'
import {
  apiActivatePane,
  apiCloseTab,
  apiCreateTab,
  apiCreateSshTab,
  apiGetPaneCwd,
} from './useTabApi'
import { apiApplyTemplate } from '../workspace/useTemplateApi'
import type { SshConnectResult } from '../remote/useSshConnectFlow'
import type { MarkReadReason } from '../notification/useNotification'
import type { SyncClientMsg } from '../../types/protocol'
import { toActiveWorkspaceId } from '../workspace/useWorkspaces'

export interface TabLifecycleOptions {
  tabs: Ref<Tab[]>
  activePaneId: Ref<string | null>
  session: {
    reorderTab: (fromId: string, toId: string) => void
    renameTab: (paneId: string, title: string) => void
  }
  ui: {
    requestCloseTab: (tabId: string) => void
    requestClosePane: (tabId: string, paneId: string) => void
    cancelClose: () => void
  }
  appSettings: {
    confirm_before_close_tab?: boolean
    inherit_cwd_for_new_tab?: boolean
  }
  activeWorkspaceId: Ref<string | null>
  workspaces: Ref<Workspace[]>
  matchWorkspace: (
    cwd: string,
    connectionId: string | undefined,
    workspaceId: string | undefined
  ) => Workspace | null
  activateWorkspace: (id: string | null) => Promise<boolean>
  cancelPendingWorkspaceActivation: () => void
  workspaceIdOfTab: (tab: Tab) => string | null
  activeWorkspacePath: Ref<string | undefined>
  notif: { clearForPaneIds: (paneIds: string[], reason: MarkReadReason) => void }
  termRefs: Record<string, any>
  webRefs?: Record<string, any>
  filesRefs?: Record<string, any>
  isMobile: Ref<boolean>
  tabBarRef: Ref<
    | { scrollTabIntoView: (paneId: string) => boolean; hasTab: (paneId: string) => boolean }
    | null
    | undefined
  >
  persist: () => void
  persistNow: () => void
  onSshConnectRef: ShallowRef<(result: SshConnectResult) => Promise<void>>
  sendSync: (msg: SyncClientMsg) => void
  showCreateTerminalError: (error: unknown) => void
}

export interface TabLifecycleState {
  newTab: {
    (cwd?: string): Promise<void>
    (cwd: string, argv: string[], title?: string): Promise<string>
    (cwd?: string, argv?: string[], title?: string, workspaceId?: string | null): Promise<void>
  }
  applyTemplate: (
    templateId: string,
    workspaceId?: string
  ) => Promise<{ tabId: string; warnings: string[] } | null>
  resolveTab: (tabId: string) => Tab | undefined
  resolveTabWorkspace: (tab: Tab) => Workspace | null
  clearResolvedTabNotifications: (tab: Tab, reason?: MarkReadReason) => void
  commitLocalActivePane: (paneId: string) => void
  scrollActiveTabIntoView: (targetPaneId: string, navGen: number) => Promise<void>
  activateTab: (tabId: string, opts?: { defer?: boolean }) => Promise<boolean>
  revealPane: (paneId: string) => Promise<boolean>
  reorderTab: (fromId: string, toId: string) => void
  onRenameTab: (paneId: string, title: string) => void
  requestCloseTab: (tabId: string) => Promise<void>
  closeTab: (tabId: string) => Promise<void>
  focusActive: () => void
}

export function useTabLifecycle(opts: TabLifecycleOptions): TabLifecycleState {
  const {
    tabs,
    activePaneId,
    session,
    ui,
    appSettings,
    activeWorkspaceId,
    workspaces,
    matchWorkspace,
    activateWorkspace,
    cancelPendingWorkspaceActivation,
    workspaceIdOfTab,
    activeWorkspacePath,
    notif,
    termRefs,
    webRefs = {},
    filesRefs = {},
    isMobile,
    tabBarRef,
    persist,
    persistNow,
    onSshConnectRef,
    sendSync,
    showCreateTerminalError,
  } = opts

  function newTab(cwd?: string): Promise<void>
  function newTab(cwd: string, argv: string[], title?: string): Promise<string>
  function newTab(
    cwd?: string,
    argv?: string[],
    title?: string,
    workspaceId?: string | null
  ): Promise<void>
  async function newTab(
    cwd?: string,
    argv?: string[],
    title?: string,
    workspaceId?: string | null
  ): Promise<string | void> {
    try {
      // When `workspaceId` is provided (e.g. from the MC overview), the
      // caller has already resolved the target workspace. Skip both the
      // active-workspace SSH auto-connect and the `activeWorkspacePath`
      // cwd fallback - otherwise the new tab would be attributed to the
      // confirmed active workspace instead of the MC-selected one.
      const useActiveFallback = workspaceId === undefined
      const activeTab = tabs.value.find(
        (tab): tab is TerminalTab => tab.type === 'terminal' && tab.paneId === activePaneId.value
      )
      const inheritsActiveCwd =
        !cwd &&
        !argv &&
        useActiveFallback &&
        appSettings.inherit_cwd_for_new_tab === true &&
        activeTab !== undefined

      // SSH tabs need their remote cwd passed to the SSH creation endpoint.
      // Local tabs instead pass the source pane id to POST /api/tabs, where the
      // server resolves its current CWD atomically with tab creation.
      let inheritedCwd: string | undefined
      const inheritedLocalPaneId =
        inheritsActiveCwd && activeTab && !activeTab.connectionId
          ? activeTab.activePaneId
          : undefined
      if (inheritsActiveCwd && activeTab?.connectionId) {
        try {
          inheritedCwd = await apiGetPaneCwd(activeTab.activePaneId)
        } catch (error) {
          console.warn('Failed to read active pane cwd for new tab:', error)
        }
      }

      // A profile-backed SSH tab needs another SSH connection, rather than a
      // local PTY pointed at its remote path. Preserve its workspace identity
      // while using the live remote cwd as the initial directory.
      if (inheritedCwd && activeTab?.connectionId) {
        const result = await apiCreateSshTab(
          activeTab.connectionId,
          inheritedCwd,
          activeTab.workspaceId
        )
        await onSshConnectRef.value(result)
        return result.pane_id
      }

      const activeWs = useActiveFallback
        ? workspaces.value.find((w) => w.id === activeWorkspaceId.value)
        : null
      if (!argv && useActiveFallback && activeWs?.connection_id) {
        const result = await apiCreateSshTab(activeWs.connection_id, activeWs.path, activeWs.id)
        await onSshConnectRef.value(result)
        return result.pane_id
      }
      // When the server resolves the CWD from a source pane, do not also send a
      // workspace path - the server prefers an explicit cwd and would ignore it.
      const effectiveCwd = inheritedLocalPaneId
        ? cwd
        : useActiveFallback
          ? (cwd ?? inheritedCwd ?? activeWorkspacePath.value)
          : cwd
      const result = await apiCreateTab(effectiveCwd, argv, title, inheritedLocalPaneId)
      const existing = tabs.value.find((t) => t.type === 'terminal' && t.paneId === result.tab_id)
      if (existing) {
        if (result.cwd && existing.type === 'terminal' && !existing.cwd) {
          existing.cwd = result.cwd
        }
        if (title && existing.type === 'terminal') existing.customTitle = title
        commitLocalActivePane(result.tab_id)
        persist()
        nextTick(() => focusActive())
        return result.pane_id
      }
      const layout = ensureSplitRoot(
        parsePaneLayout(result.layout) ?? {
          type: 'leaf',
          paneId: result.pane_id,
          title: 'Terminal',
          ratio: 1,
          zoomed: false,
        }
      )
      tabs.value.push({
        type: 'terminal',
        paneId: result.tab_id,
        layout,
        activePaneId: result.pane_id,
        paneMru: [result.pane_id],
        broadcastMode: false,
        broadcastActivity: 0,
        customTitle: title,
        cwd: result.cwd ?? undefined,
      })
      commitLocalActivePane(result.tab_id)
      persist()
      nextTick(() => focusActive())
      return result.pane_id
    } catch (e) {
      console.error('Failed to create tab:', e)
      if (argv) throw e
      showCreateTerminalError(e)
      return ''
    }
  }

  /** Apply a layout template: create a new tab from a saved template.
   *  Backend broadcasts `TabCreated` which may race with the REST response,
   *  so we dedup by tab_id (same pattern as `newTab`). Returns warnings
   *  surfaced by the backend (e.g. missing plugin, downgraded SSH pane). */
  async function applyTemplate(
    templateId: string,
    workspaceId?: string
  ): Promise<{ tabId: string; warnings: string[] } | null> {
    try {
      const result = await apiApplyTemplate({ template_id: templateId, workspace_id: workspaceId })

      // Determine the workspace this new tab belongs to. Prefer the explicit
      // workspace_id requested by the caller; fall back to matching by the
      // cwd / connection_id returned by the backend.
      const targetWorkspace = workspaceId
        ? (workspaces.value.find((w) => w.id === workspaceId) ?? null)
        : matchWorkspace(result.cwd ?? '', result.connection_id ?? undefined, undefined)
      const targetWorkspaceId = toActiveWorkspaceId(targetWorkspace?.id)

      const tabFields = {
        cwd: result.cwd ?? undefined,
        connectionId: result.connection_id ?? undefined,
        workspaceId: targetWorkspaceId ?? undefined,
      }

      const existing = tabs.value.find((t) => t.type === 'terminal' && t.paneId === result.tab_id)
      if (existing) {
        Object.assign(existing, tabFields)
        commitLocalActivePane(result.tab_id)
        if (targetWorkspace && targetWorkspaceId !== activeWorkspaceId.value) {
          await activateWorkspace(targetWorkspaceId)
        }
        persist()
        nextTick(() => focusActive())
        return { tabId: result.tab_id, warnings: result.warnings }
      }
      const layout = ensureSplitRoot(result.layout)
      const firstPaneId = findFirstLeaf(layout).paneId
      tabs.value.push({
        type: 'terminal',
        paneId: result.tab_id,
        layout,
        activePaneId: firstPaneId,
        paneMru: [firstPaneId],
        broadcastMode: false,
        broadcastActivity: 0,
        ...tabFields,
      })
      commitLocalActivePane(result.tab_id)
      if (targetWorkspace && targetWorkspaceId !== activeWorkspaceId.value) {
        await activateWorkspace(targetWorkspaceId)
      }
      persist()
      nextTick(() => focusActive())
      return { tabId: result.tab_id, warnings: result.warnings }
    } catch (e) {
      console.error('Failed to apply template:', e)
      throw e
    }
  }

  function resolveTab(tabId: string): Tab | undefined {
    let tab = tabs.value.find((t) => t.paneId === tabId)
    if (!tab) {
      tab = tabs.value.find((t) => {
        if (t.type !== 'terminal') return false
        return !!findLeaf(t.layout, tabId)
      })
    }
    return tab
  }

  function resolveTabWorkspace(tab: Tab) {
    return tab.type === 'terminal'
      ? matchWorkspace(tab.cwd ?? '', tab.connectionId, tab.workspaceId)
      : tab.workspaceId
        ? (workspaces.value.find((w) => w.id === tab.workspaceId) ?? null)
        : null
  }

  function clearResolvedTabNotifications(tab: Tab, reason: MarkReadReason = 'tab_activate') {
    const activatedPaneIds =
      tab.type === 'terminal'
        ? [tab.paneId, ...getAllLeaves(tab.layout).map((l) => l.paneId)]
        : [tab.paneId]
    notif.clearForPaneIds(activatedPaneIds, reason)
  }

  function commitLocalActivePane(paneId: string) {
    nextRevealNavGen()
    activePaneId.value = paneId
  }

  async function scrollActiveTabIntoView(targetPaneId: string, navGen: number) {
    await nextTick()
    if (navGen !== currentRevealNavGen()) return
    if (tabBarRef.value?.scrollTabIntoView(targetPaneId)) return
    await nextTick()
    if (navGen !== currentRevealNavGen()) return
    tabBarRef.value?.scrollTabIntoView(targetPaneId)
  }

  async function activateTab(tabId: string, opts?: { defer?: boolean }): Promise<boolean> {
    const gen = nextRevealNavGen()
    const defer = opts?.defer === true
    let tab = resolveTab(tabId)
    if (!tab) return false

    const targetWs = resolveTabWorkspace(tab)
    const targetWorkspaceId = toActiveWorkspaceId(targetWs?.id)
    const needsSwitch =
      tab.type === 'terminal'
        ? targetWorkspaceId !== activeWorkspaceId.value
        : !!targetWs && targetWorkspaceId !== activeWorkspaceId.value
    if (needsSwitch) {
      try {
        const committed = await activateWorkspace(targetWorkspaceId)
        if (!committed) return false
      } catch {
        return false
      }
      if (gen !== currentRevealNavGen()) return false
      tab = resolveTab(tabId)
      if (!tab) return false
    } else {
      cancelPendingWorkspaceActivation()
    }

    if (!defer) {
      activePaneId.value = tab.paneId
      clearResolvedTabNotifications(tab)
    }

    if (tab.type === 'terminal') {
      try {
        await apiActivatePane(tab.paneId, tab.activePaneId)
      } catch (e) {
        if (defer) return false
        console.error('Failed to activate pane:', e)
      }
      if (gen !== currentRevealNavGen()) return false
    }

    if (!defer) {
      persist()
      nextTick(() => focusActive())
      void scrollActiveTabIntoView(tab.paneId, gen)
      return gen === currentRevealNavGen()
    }

    if (gen !== currentRevealNavGen()) return false
    const live = resolveTab(tabId)
    if (!live) return false
    activePaneId.value = live.paneId
    clearResolvedTabNotifications(live)
    persist()
    nextTick(() => focusActive())
    void scrollActiveTabIntoView(live.paneId, gen)
    return true
  }

  async function revealPane(paneId: string): Promise<boolean> {
    const gen = nextRevealNavGen()
    let tab = resolveTab(paneId)
    if (!tab) return false

    const targetWs = resolveTabWorkspace(tab)
    const targetWorkspaceId = toActiveWorkspaceId(targetWs?.id)
    const needsSwitch =
      tab.type === 'terminal'
        ? targetWorkspaceId !== activeWorkspaceId.value
        : !!targetWs && targetWorkspaceId !== activeWorkspaceId.value
    if (needsSwitch) {
      try {
        const committed = await activateWorkspace(targetWorkspaceId)
        if (!committed) return false
      } catch {
        return false
      }
      if (gen !== currentRevealNavGen()) return false
      tab = resolveTab(paneId)
      if (!tab) return false
    } else {
      cancelPendingWorkspaceActivation()
    }

    await nextTick()
    if (gen !== currentRevealNavGen()) return false
    tab = resolveTab(paneId)
    if (!tab) return false

    if (!isMobile.value) {
      let tabElementFound = false
      for (let attempt = 0; attempt < 5; attempt++) {
        if (tabBarRef.value?.hasTab(tab.paneId)) {
          tabElementFound = true
          break
        }
        if (attempt < 4) {
          await new Promise((resolve) => setTimeout(resolve, 50))
          if (gen !== currentRevealNavGen()) return false
        }
      }
      if (!tabElementFound) return false
      if (gen !== currentRevealNavGen()) return false
      tab = resolveTab(paneId)
      if (!tab) return false
    }

    if (tab.type === 'terminal') {
      try {
        await apiActivatePane(tab.paneId, tab.activePaneId)
      } catch {
        return false
      }
      if (gen !== currentRevealNavGen()) return false
    }

    tab = resolveTab(paneId)
    if (!tab) return false

    activePaneId.value = tab.paneId
    clearResolvedTabNotifications(tab, 'goto')
    persist()
    nextTick(() => focusActive())

    tabBarRef.value?.scrollTabIntoView(tab.paneId)
    return true
  }

  function reorderTab(fromId: string, toId: string) {
    session.reorderTab(fromId, toId)
    persist()
    // Broadcast the full local tab order so other clients can mirror it.
    // The server filters to tabs it tracks and echoes the canonical order.
    const tabIds = tabs.value.map((t) => t.paneId)
    if (tabIds.length > 1) {
      sendSync({ type: 'tab_reordered', tab_ids: tabIds })
    }
  }

  function onRenameTab(paneId: string, title: string) {
    session.renameTab(paneId, title)
    persist()
    sendSync({ type: 'rename_tab', tab_id: paneId, title })
  }

  async function requestCloseTab(tabId: string) {
    const tab = tabs.value.find((t) => t.paneId === tabId)
    if (!tab) return

    if (tab.type !== 'terminal') {
      await closeTab(tabId)
      return
    }

    if (appSettings.confirm_before_close_tab === false) {
      await closeTab(tabId)
      return
    }

    ui.requestCloseTab(tabId)
  }

  async function closeTab(tabId: string) {
    const tab = tabs.value.find((t) => t.paneId === tabId)
    if (!tab) return

    const closedPaneIds =
      tab.type === 'terminal'
        ? [tab.paneId, ...getAllLeaves(tab.layout).map((l) => l.paneId)]
        : [tab.paneId]
    if (tab.type === 'terminal') {
      try {
        await apiCloseTab(tabId)
      } catch (e) {
        console.error('Failed to close tab:', e)
        return
      }
    }

    if (tab.type === 'plugin') {
      invalidatePluginPreview(tab.paneId)
    } else if (tab.type === 'terminal') {
      for (const leaf of getAllLeaves(tab.layout)) {
        if (leaf.kind === 'plugin') invalidatePluginPreview(leaf.paneId)
        delete termRefs[leaf.paneId]
        clearFileWorkspaceState(leaf.paneId)
      }
    }

    notif.clearForPaneIds(closedPaneIds, 'tab_close')

    const idx = tabs.value.findIndex((t) => t.paneId === tabId)
    if (idx === -1) return

    const closedWorkspaceId = workspaceIdOfTab(tab)
    const workspaceIdxBefore = tabs.value
      .slice(0, idx)
      .filter((candidate) => workspaceIdOfTab(candidate) === closedWorkspaceId).length

    tabs.value.splice(idx, 1)
    if (tab.type === 'plugin') persistNow()

    if (tabs.value.length === 0) {
      await newTab()
      return
    }

    if (activePaneId.value === tabId) {
      let successor = pickSuccessorTab(
        tabs.value,
        closedWorkspaceId,
        workspaceIdxBefore,
        idx,
        workspaceIdOfTab
      )
      // Close-induced reselection is the newest navigation: supersede any in-flight
      // deferred/supervised hop so a late older-generation commit cannot clobber it.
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
            ) ?? tabs.value[Math.min(idx, tabs.value.length - 1)]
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
    }

    if (tab.type !== 'plugin') persist()
    nextTick(() => focusActive())
  }

  // Renaming a tab opens an inline <input> on double-click and focuses it, but
  // activation is async (it awaits the server) and only focuses the terminal on
  // a later tick. That deferred focus lands *after* the rename input has taken
  // focus, and the resulting blur closes the editor — which made renaming feel
  // impossible to trigger (measured: input focused, stolen 8 ms later).
  function focusActive() {
    if (!activePaneId.value) return
    const tab = tabs.value.find((t) => t.paneId === activePaneId.value)
    if (!tab) return
    if (tab.type === 'terminal') {
      const focused = typeof document === 'undefined' ? null : document.activeElement
      if (isRenamingTabTitle(focused)) return
      const paneId = tab.activePaneId
      const paneRef: any = termRefs[paneId] ?? webRefs[paneId] ?? filesRefs[paneId]
      if (paneRef && typeof paneRef.setOutputListener === 'function') {
        for (const leaf of getAllLeaves(tab.layout)) {
          if (termRefs[leaf.paneId]?.isComposing()) return
        }
        if (!isKbTypingLocked()) {
          for (const leaf of getAllLeaves(tab.layout)) {
            if (leaf.paneId !== paneId) {
              termRefs[leaf.paneId]?.blur()
            }
          }
          paneRef.focus()
        }
        paneRef.fit?.()
      } else if (!isKbTypingLocked()) {
        // Web and file previews have their own focus target, not an xterm.
        for (const leaf of getAllLeaves(tab.layout)) {
          if (leaf.paneId !== paneId) {
            termRefs[leaf.paneId]?.blur()
          }
        }
        paneRef?.focus?.()
      }
    }
  }

  return {
    newTab,
    applyTemplate,
    resolveTab,
    resolveTabWorkspace,
    clearResolvedTabNotifications,
    commitLocalActivePane,
    scrollActiveTabIntoView,
    activateTab,
    revealPane,
    reorderTab,
    onRenameTab,
    requestCloseTab,
    closeTab,
    focusActive,
  }
}
