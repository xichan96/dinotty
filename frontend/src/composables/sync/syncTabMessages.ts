import { nextTick } from 'vue'
import type {
  SyncTabList,
  SyncTabCreated,
  SyncTabClosed,
  SyncTabActivated,
  SyncTabRenamed,
  SyncTabWorkspaceUpdated,
  SyncTabReordered,
  SyncLayoutUpdated,
} from '../../types/protocol'
import type { Tab, TerminalTab } from '../../types/pane'
import {
  getAllLeaves,
  findFirstLeaf,
  findLeaf,
  migrateTab,
  migratePreviewToLeaf,
  ensureSplitRoot,
  parsePaneLayout,
} from '../../types/pane'
import {
  initializePaneMru,
  reconcilePaneMru,
  removePaneFromMru,
  touchPaneMru,
} from '../../types/paneMru'
import { apiCreatePluginTab } from '../layout/useTabApi'
import { clearFileWorkspaceState } from '../workspace/useFileWorkspaceState'
import { pickSuccessorTab } from '../../utils/tabSuccessor'
import { currentRevealNavGen, nextRevealNavGen } from '../../utils/navGen'
import { workspaceIdFromPaneId } from '../../utils/pluginPaneId'
import { isWorkspaceListReceived, schedulePendingAutoNewTab } from './syncEventBus'
import type { SyncContext } from './syncContext'

/**
 * Tab-family sync messages. They are plain functions over the composable's
 * context so the main module stays a socket lifecycle plus a dispatcher.
 */

export async function applyTabList(ctx: SyncContext, msg: SyncTabList): Promise<void> {
  const { tabs, activePaneId, detached } = ctx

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
          nextTick(() => ctx.focusActive())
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
      const saved = ctx.getSavedTab(tab.pane_id)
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
            : (tab.workspace_id ?? migrated?.workspaceId ?? workspaceIdFromPaneId(tab.tab_id)),
      })
    }
  }

  // Migrate legacy plugin tabs from localStorage: convert to TerminalTab
  // with a plugin leaf and register with the backend so they gain a
  // `tab_layouts` entry (required for Mode A drag-and-drop merge).
  for (const st of ctx.readSavedTabs()) {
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
  ctx.pruneStaleEntries()
  tabs.value = tabs.value.filter((t) => {
    if (t.type === 'plugin') return true
    // Protect recently-created tabs from being pruned (race with REST response)
    if (ctx.recentlyCreated.has(t.paneId)) return true
    return (
      serverTabIds.has(t.paneId) || getAllLeaves(t.layout).some((l) => serverLeafIds.has(l.paneId))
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
        await ctx.withSuppressed(async () => {
          targetTab.activePaneId = remoteActivePaneId
          activePaneId.value = targetTab.paneId
        })
      }
    }
  }

  if (msg.tabs.length === 0 && tabs.value.length === 0) {
    if (isWorkspaceListReceived()) {
      void ctx.newTab()
    } else {
      schedulePendingAutoNewTab(() => void ctx.newTab())
    }
  }

  if (!activePaneId.value || !tabs.value.some((t) => t.paneId === activePaneId.value)) {
    if (tabs.value.length > 0) {
      activePaneId.value = tabs.value[0].paneId
    }
  }

  ctx.persist()
  nextTick(() => ctx.focusActive())
}

export function applyTabCreated(ctx: SyncContext, msg: SyncTabCreated): void {
  const { tabs, activePaneId } = ctx
  // A detached window only ever renders its own tab.
  if (ctx.detached) return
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
    if (workspaceRepaired) ctx.persist()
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
    ctx.markRecentlyCreated(msg.tab_id)
    activePaneId.value = msg.tab_id
    ctx.persist()
    nextTick(() => ctx.focusActive())
  }
}

export async function applyTabClosed(ctx: SyncContext, msg: SyncTabClosed): Promise<void> {
  const { tabs, activePaneId, detached, activeWorkspaceId } = ctx
  // The window exists to show one tab; the tab is gone, so ask the shell
  // to close the window rather than rotating to a sibling tab.
  if (detached) {
    if (msg.pane_id === detached.tabId) detached.onTabClosed?.(detached.tabId)
    return
  }
  // A tab closed from any client also ends its detached window (the
  // window closes itself); stop hiding the id and let the tab be pruned.
  ctx.detachedWindows.handleClosed(msg.pane_id)
  // Match by tab paneId only. The backend always broadcasts
  // `tab_closed` with the tab's paneId (a.k.a. tab_id), never a leaf
  // paneId. A previous fallback that searched layouts by leaf paneId
  // was liable to remove the wrong tab after a Mode A merge: the src
  // plugin tab's paneId equals its leaf paneId, so once the plugin leaf
  // was inserted into the dst tab the fallback would find and destroy
  // the dst tab.
  const tabIdx = tabs.value.findIndex((t) => t.type === 'terminal' && t.paneId === msg.pane_id)
  if (tabIdx !== -1) {
    const tab = tabs.value[tabIdx] as TerminalTab
    const closedWorkspaceId = ctx.workspaceIdOfTab(tab)
    const workspaceIdxBefore = tabs.value
      .slice(0, tabIdx)
      .filter((candidate) => ctx.workspaceIdOfTab(candidate) === closedWorkspaceId).length
    for (const leaf of getAllLeaves(tab.layout)) {
      delete ctx.termRefs[leaf.paneId]
      clearFileWorkspaceState(leaf.paneId)
    }
    tabs.value.splice(tabIdx, 1)
    if (tabs.value.length === 0) {
      void ctx.newTab()
    } else if (activePaneId.value === tab.paneId) {
      let successor = pickSuccessorTab(
        tabs.value,
        closedWorkspaceId,
        workspaceIdxBefore,
        tabIdx,
        ctx.workspaceIdOfTab
      )
      const gen = nextRevealNavGen()
      const successorWorkspaceId = successor ? ctx.workspaceIdOfTab(successor) : null
      if (successor && successorWorkspaceId !== activeWorkspaceId.value) {
        let workspaceCommitted = false
        try {
          workspaceCommitted = await ctx.activateWorkspace(successorWorkspaceId)
        } catch {
          // Keep the current workspace and select one of its remaining tabs below.
        }
        if (!workspaceCommitted || gen !== currentRevealNavGen()) {
          successor =
            tabs.value.find(
              (candidate) => ctx.workspaceIdOfTab(candidate) === activeWorkspaceId.value
            ) ?? tabs.value[Math.min(tabIdx, tabs.value.length - 1)]
          const fallbackWorkspaceId = successor ? ctx.workspaceIdOfTab(successor) : null
          if (successor && fallbackWorkspaceId !== activeWorkspaceId.value) {
            try {
              await ctx.activateWorkspace(fallbackWorkspaceId)
            } catch {
              // Keep the positional fallback selected if its workspace hop also fails.
            }
          }
        }
      } else {
        ctx.cancelPendingWorkspaceActivation()
      }
      if (gen === currentRevealNavGen()) {
        activePaneId.value = successor?.paneId ?? null
      }
      ctx.persist()
      nextTick(() => ctx.focusActive())
    }
  }
}

export async function applyTabActivated(ctx: SyncContext, msg: SyncTabActivated): Promise<void> {
  // Global activation is a main-window concern. Mirroring it here would
  // steal focus between the window's panes (and, on tab_list, point the
  // local store at a tab this window does not render).
  if (ctx.detached) return
  const cur = ctx.tabs.value.find((t) => t.paneId === ctx.activePaneId.value)
  if (!cur || cur.type !== 'plugin') {
    const targetTab = ctx.tabs.value.find((t) => {
      if (t.type !== 'terminal') return false
      return !!findLeaf(t.layout, msg.pane_id)
    }) as TerminalTab | undefined
    if (targetTab) {
      await ctx.withSuppressed(async () => {
        targetTab.paneMru = touchPaneMru(targetTab.paneMru, msg.pane_id)
        targetTab.activePaneId = msg.pane_id
        ctx.activePaneId.value = targetTab.paneId
      })
    }
  }
}

export function applyTabRenamed(ctx: SyncContext, msg: SyncTabRenamed): void {
  const targetTab = ctx.tabs.value.find((t) => t.paneId === msg.tab_id)
  if (targetTab) {
    ;(targetTab as TerminalTab).customTitle = msg.title
  }
}

export function applyTabWorkspaceUpdated(ctx: SyncContext, msg: SyncTabWorkspaceUpdated): void {
  // Authoritative mirror: the broadcast includes the sender. `null`
  // clears the explicit assignment so derived attribution takes over.
  const targetTab = ctx.tabs.value.find((t) => t.paneId === msg.tab_id)
  if (targetTab) {
    targetTab.workspaceId = msg.workspace_id ?? undefined
    ctx.persist()
  }
}

export async function applyTabReordered(ctx: SyncContext, msg: SyncTabReordered): Promise<void> {
  if (ctx.detached) return
  // Apply the server's canonical order to the tabs we have. Tabs not in
  // the list (e.g. local-only plugin tabs) keep their slots; only the
  // listed tabs are rearranged into the given sequence. withSuppressed
  // guards against re-broadcasting while the local array is being moved.
  const orderSet = new Set(msg.tab_ids)
  const listed = msg.tab_ids
    .map((id) => ctx.tabs.value.find((t) => t.paneId === id))
    .filter((t): t is Tab => !!t)
  if (listed.length === 0) return
  await ctx.withSuppressed(async () => {
    let k = 0
    ctx.tabs.value = ctx.tabs.value.map((t) => (orderSet.has(t.paneId) ? listed[k++]! : t))
  })
  ctx.persist()
}

export async function applyLayoutUpdated(ctx: SyncContext, msg: SyncLayoutUpdated): Promise<void> {
  const { tabs, activePaneId, detached } = ctx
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

    await ctx.withSuppressed(async () => {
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
      ctx.sendLayoutSync(targetTab.paneId, targetTab.layout, targetTab.activePaneId, {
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

    ctx.persist()
    nextTick(() => {
      getAllLeaves(targetTab.layout).forEach((l) => ctx.termRefs[l.paneId]?.fit())
      if (activePaneId.value === targetTab.paneId) {
        ctx.focusActive()
      }
    })
  }
}
