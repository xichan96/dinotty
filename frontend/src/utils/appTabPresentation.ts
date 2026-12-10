// Pure derivations the app shell makes from the tab store: workspace matching
// for the visible tab strip, per-tab notification severity and notification
// pane labels. Kept out of `useAppCore` so the rules are testable without the
// whole orchestration graph.
import { getAllLeaves } from '../types/pane'
import type { Tab } from '../types/pane'
import { DEFAULT_WORKSPACE_ID, toActiveWorkspaceId } from '../composables/workspace/useWorkspaces'
import { workspaceIdFromPaneId } from './pluginPaneId'

export interface WorkspaceMatch {
  id: string
  name: string
}

export type MatchWorkspace = (
  cwd: string,
  connectionId?: string,
  workspaceId?: string
) => WorkspaceMatch | null

export function workspaceIdOfTab(tab: Tab, matchWorkspace: MatchWorkspace): string | null {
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

export interface VisibleTabsOptions {
  isDetached: (paneId: string) => boolean
  matchWorkspace: MatchWorkspace
  activeWorkspaceId: string | null
}

/**
 * Tabs the main window's strip should show: detached tabs are hidden, plugin
 * tabs always pass, terminal tabs are filtered by workspace (default workspace
 * also keeps tabs that belong to none). Indices are renumbered 1-based within
 * the current workspace.
 */
export function visibleTabs<T extends { paneId: string }>(
  tabList: T[],
  tabs: Tab[],
  options: VisibleTabsOptions
): Array<T & { index: number }> {
  const list = tabList.filter((info) => {
    if (options.isDetached(info.paneId)) return false
    const rawTab = tabs.find((t) => t.paneId === info.paneId)
    if (!rawTab) return false
    if (rawTab.type === 'plugin') return true
    const ws = options.matchWorkspace(rawTab.cwd ?? '', rawTab.connectionId, rawTab.workspaceId)
    if (options.activeWorkspaceId) return ws?.id === options.activeWorkspaceId
    return !ws || ws.id === DEFAULT_WORKSPACE_ID
  })
  return list.map((t, i) => ({ ...t, index: i + 1 }))
}

/** Roll up notification severity across every leaf of each tab. */
export function buildTabIndicators(
  tabs: Tab[],
  enabled: boolean,
  aggregateSeverity: (paneIds: string[]) => string | null
): Record<string, string> {
  const result: Record<string, string> = {}
  if (!enabled) return result
  for (const tab of tabs) {
    const paneIds =
      tab.type === 'terminal'
        ? [tab.paneId, ...getAllLeaves(tab.layout).map((leaf) => leaf.paneId)]
        : [tab.paneId]
    const severity = aggregateSeverity(paneIds)
    if (severity) result[tab.paneId] = severity
  }
  return result
}

/** Labels notification payloads with workspace and split-leaf context. */
export function buildNotificationPaneLabels(
  tabs: Tab[],
  workspaces: WorkspaceMatch[],
  matchWorkspace: MatchWorkspace
): Record<string, string> {
  const result: Record<string, string> = {}
  for (const tab of tabs) {
    if (tab.type === 'terminal') {
      const ws = matchWorkspace(tab.cwd ?? '', tab.connectionId, tab.workspaceId)
      const wsPrefix = ws ? `${ws.name} › ` : ''
      const leaves = getAllLeaves(tab.layout)
      const activeLeaf = leaves.find((leaf) => leaf.paneId === tab.activePaneId)
      const tabTitle = tab.customTitle ?? activeLeaf?.title ?? ''
      for (const leaf of leaves) {
        if (leaves.length > 1 && tabTitle && tabTitle !== leaf.title) {
          result[leaf.paneId] = `${wsPrefix}${tabTitle} / ${leaf.title}`
        } else {
          result[leaf.paneId] = `${wsPrefix}${leaf.title}`
        }
      }
    } else {
      const ws = tab.workspaceId ? workspaces.find((w) => w.id === tab.workspaceId) : null
      result[tab.paneId] = ws ? `${ws.name} › ${tab.title}` : tab.title
    }
  }
  return result
}
