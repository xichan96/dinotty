// Stable Vue key for a tab: the first leaf id for terminal tabs, else the tab id.
import { findFirstLeaf, type Tab } from '../types/pane'

export function tabKey(tab: Tab): string {
  if (tab.type !== 'terminal') return tab.paneId
  const leaf = findFirstLeaf(tab.layout)
  return leaf ? leaf.paneId : tab.paneId
}
