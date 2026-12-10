// Close-pane/close-tab confirmation flow for the app shell.
import type { Ref } from 'vue'
import { findLeaf, paneKind, type Tab } from '../../types/pane'

export interface PaneCloseDeps {
  tabs: Ref<Tab[]>
  appSettings: { confirm_before_close_tab: boolean | null }
  splitPane: { closePane: (paneId: string) => Promise<boolean> }
  closeTab: (tabId: string) => Promise<void>
  ui: { requestClosePane: (tabId: string, paneId: string) => void; cancelClose: () => void }
}

export function usePaneCloseActions(deps: PaneCloseDeps) {
  async function onClosePane(tabId: string, paneId: string) {
    const tab = deps.tabs.value.find((item) => item.paneId === tabId)
    if (!tab) return

    if (tab.type !== 'terminal') {
      const closed = await deps.splitPane.closePane(paneId)
      if (!closed) await deps.closeTab(tabId)
      return
    }

    // Files/web/plugin panes are view-only: closing one does not terminate a
    // PTY, so no terminal-session confirmation applies.
    const leaf = findLeaf(tab.layout, paneId)
    if (leaf && paneKind(leaf) !== 'terminal') {
      const closed = await deps.splitPane.closePane(paneId)
      if (!closed) await deps.closeTab(tabId)
      return
    }

    if (deps.appSettings.confirm_before_close_tab === false) {
      const closed = await deps.splitPane.closePane(paneId)
      if (!closed) await deps.closeTab(tabId)
      return
    }

    deps.ui.requestClosePane(tabId, paneId)
  }

  async function onConfirmClose(tabId: string, paneId: string | null) {
    if (paneId) {
      const closed = await deps.splitPane.closePane(paneId)
      if (!closed && tabId) await deps.closeTab(tabId)
    } else if (tabId) {
      await deps.closeTab(tabId)
    }
    deps.ui.cancelClose()
  }

  return { onClosePane, onConfirmClose }
}
