import { type Ref, nextTick } from 'vue'
import type { Tab, TerminalTab } from '../../types/pane'
import type { Workspace } from '../../types/workspace'
import { parsePaneLayout } from '../../types/pane'

export type SshConnectResult = import('../layout/useTabApi').SshTabResult

export interface SshConnectFlowOptions {
  tabs: Ref<Tab[]>
  activeWorkspaceId: Ref<string | null>
  workspaces: Ref<Workspace[]>
  syncWs: { markRecentlyCreated: (id: string) => void }
  sshAuth: { submit: (responses: string[]) => void; cancel: () => void }
  sshPanelRef: Ref<{ open: () => void } | null | undefined>
  ensureSplitRoot: (layout: any) => any
  commitLocalActivePane: (paneId: string) => void
  persist: () => void
  focusActive: () => void
}

export interface SshConnectFlowState {
  onSshConnect: (result: SshConnectResult) => Promise<void>
  onSshReconnect: () => void
  onSshAuthSubmit: (responses: string[]) => void
  onSshAuthCancel: () => void
}

export function useSshConnectFlow(opts: SshConnectFlowOptions): SshConnectFlowState {
  const {
    tabs,
    activeWorkspaceId,
    workspaces,
    syncWs,
    sshAuth,
    sshPanelRef,
    ensureSplitRoot,
    commitLocalActivePane,
    persist,
    focusActive,
  } = opts

  // NB: server switching deliberately does NOT live here. Navigating the whole
  // WebView to another origin deadlocks the desktop app (no address bar, and
  // the origin won't match on the way back). Switching goes through
  // `switchServer()` in `activeServer.ts`, which relays via the hub instead.

  async function onSshConnect(result: SshConnectResult) {
    const resolvedConnectionId =
      result.connection_id ??
      workspaces.value.find((w) => w.id === activeWorkspaceId.value)?.connection_id
    // A quick connect answers without a workspace field.
    const resolvedWorkspaceId =
      ('workspace_id' in result ? result.workspace_id : null) ??
      activeWorkspaceId.value ??
      undefined

    const existing = tabs.value.find((t) => t.paneId === result.tab_id)
    if (existing) {
      if (existing.type === 'terminal') {
        if (resolvedConnectionId && !existing.connectionId) {
          existing.connectionId = resolvedConnectionId
        }
        if (resolvedWorkspaceId) {
          existing.workspaceId = resolvedWorkspaceId
        }
      }
      commitLocalActivePane(result.tab_id)
      persist()
      nextTick(() => focusActive())
      return
    }
    syncWs.markRecentlyCreated(result.tab_id)
    tabs.value.push({
      type: 'terminal',
      paneId: result.tab_id,
      layout: ensureSplitRoot(
        parsePaneLayout(result.layout) ?? {
          type: 'leaf',
          paneId: result.pane_id,
          title: 'Terminal',
          ratio: 1,
          zoomed: false,
        }
      ),
      activePaneId: result.pane_id,
      paneMru: [result.pane_id],
      broadcastMode: false,
      broadcastActivity: 0,
      connectionId: resolvedConnectionId,
      workspaceId: resolvedWorkspaceId,
    })
    commitLocalActivePane(result.tab_id)
    persist()
    nextTick(() => focusActive())
  }

  function onSshReconnect() {
    sshPanelRef.value?.open()
  }

  const onSshAuthSubmit = (responses: string[]) => sshAuth.submit(responses)
  const onSshAuthCancel = () => sshAuth.cancel()

  return { onSshConnect, onSshReconnect, onSshAuthSubmit, onSshAuthCancel }
}
