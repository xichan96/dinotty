import type { Ref } from 'vue'
import type { Tab, TerminalTab, DropPosition } from '../../types/pane'
import { findLeaf, getAllLeaves } from '../../types/pane'
import type { useSplitPane } from './useSplitPane'
import type { useDetachedWindows } from './useDetachedWindows'
import type { useSyncWebSocket } from '../sync/useSyncWebSocket'

/**
 * Tab / split drag orchestration owned by the app shell.
 *
 * Kept out of `useAppCore` so the shell stays a wiring surface; every handler
 * here only translates a drag or drop event into split-pane / detached-window
 * calls.
 */
export function useAppTabDrag(opts: {
  tabs: Ref<Tab[]>
  activePaneId: Ref<string | null>
  persist: () => void
  sendLayoutSync: ReturnType<typeof useSyncWebSocket>['sendLayoutSync']
  splitPane: ReturnType<typeof useSplitPane>
  detachedWindows: ReturnType<typeof useDetachedWindows>
  commitLocalActivePane: (paneId: string) => void
}) {
  const { tabs, activePaneId, persist, sendLayoutSync, splitPane, detachedWindows } = opts

  function onDividerDragEnd(tab: Tab) {
    if (tab.type === 'terminal') {
      persist()
      sendLayoutSync(tab.paneId, tab.layout, tab.activePaneId)
    }
  }

  function onDropOnTab(srcTabId: string, srcPaneId: string, dstTabId: string, pos: DropPosition) {
    // Find the active pane in dst tab as the drop target
    const dstTab = tabs.value.find((t) => t.paneId === dstTabId)
    if (!dstTab || dstTab.type !== 'terminal') return
    const direction = pos === 'left' || pos === 'right' ? 'left' : ('right' as const)
    void splitPane.movePaneToTab(srcTabId, srcPaneId, dstTabId, dstTab.activePaneId, direction)
  }

  function onDropExtract(srcTabId: string, srcPaneId: string, _targetIndex: number) {
    void splitPane.promotePaneToTab(srcTabId, srcPaneId)
  }

  /**
   * Drag a split pane header out of the main window: promote the pane to a tab
   * of its own, then open that tab in a native window. The new tab is not
   * activated locally — it is about to unmount, and flashing it in the main
   * window first would fight the detached window's attach. A single-pane tab
   * has no header, so the fallback only guards stale layouts.
   */
  async function detachPaneToWindow(srcTabId: string, paneId: string): Promise<void> {
    const tab = tabs.value.find(
      (candidate): candidate is TerminalTab =>
        candidate.type === 'terminal' && candidate.paneId === srcTabId
    )
    if (!tab) return
    if (getAllLeaves(tab.layout).length <= 1) {
      await detachedWindows.detachTab(srcTabId)
      return
    }
    const newTabId = await splitPane.promotePaneToTab(srcTabId, paneId, { activate: false })
    if (!newTabId) return
    const opened = await detachedWindows.detachTab(newTabId)
    // Keep the extracted pane reachable when the native window could not open.
    if (!opened) opts.commitLocalActivePane(newTabId)
  }

  function onMergeTabIntoPane(
    srcTabId: string,
    targetPaneId: string,
    direction: 'left' | 'right' | 'top' | 'bottom'
  ) {
    // Mode A: merge whole source tab as subtree into a pane of another tab.
    const dstTab = tabs.value.find(
      (t) => t.type === 'terminal' && !!findLeaf(t.layout, targetPaneId)
    ) as TerminalTab | undefined
    if (!dstTab) return
    if (dstTab.paneId === srcTabId) return // self-loop guard
    void splitPane.moveTabToPane(srcTabId, dstTab.paneId, targetPaneId, direction)
  }

  function onPaneDragHoverSwitch(e: Event) {
    const detail = (e as CustomEvent).detail as { tabId: string } | undefined
    if (!detail?.tabId) return
    // Switch active tab to allow dropping into its panes
    const tab = tabs.value.find((t) => t.paneId === detail.tabId)
    if (!tab) return
    activePaneId.value = tab.paneId
  }

  return {
    onDividerDragEnd,
    onDropOnTab,
    onDropExtract,
    detachPaneToWindow,
    onMergeTabIntoPane,
    onPaneDragHoverSwitch,
  }
}
