// The plugin-facing active pane: the focused leaf inside the active terminal
// tab, else the top-level active pane id. Listeners are notified on change.
import { computed, watch, type Ref } from 'vue'
import type { Tab } from '../../types/pane'

export function usePluginActivePane(tabs: Ref<Tab[]>, activePaneId: Ref<string | null>) {
  const pluginActivePaneId = computed(() => {
    const tab = tabs.value.find((item) => item.paneId === activePaneId.value)
    return tab?.type === 'terminal' ? tab.activePaneId : activePaneId.value
  })
  const pluginActivePaneListeners = new Set<(paneId: string | null) => void>()
  watch(pluginActivePaneId, (paneId) => {
    for (const listener of pluginActivePaneListeners) listener(paneId)
  })
  return { pluginActivePaneId, pluginActivePaneListeners }
}
