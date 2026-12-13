import { reactive } from 'vue'
import type { LoadedPlugin, QuickPickOptions } from './pluginLoaderTypes'

// ─── Module Scope State ───────────────────────────────────────────────────────

export const loadedPlugins = reactive(new Map<string, LoadedPlugin>())
export const pluginCommands = reactive(new Map<string, { pluginId: string; handler: () => void }>())
export const pluginQuickPicks = reactive(
  new Map<string, { pluginId: string; options: QuickPickOptions }>()
)
export const pluginWatchSockets = new Map<string, Set<WebSocket>>()

// ─── CSS Management ───────────────────────────────────────────────────────────

export function removePluginCSS(id: string) {
  document
    .querySelectorAll(`link[data-plugin-id="${id}"], style[data-plugin-id="${id}"]`)
    .forEach((el) => el.remove())
}
