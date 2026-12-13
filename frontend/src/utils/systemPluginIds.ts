/**
 * Reserved ids for host-owned plugin pages.
 *
 * These pages are rendered from `HOST_PLUGIN_VIEWS` and are not installed
 * plugins: they never appear in `/api/plugins`, cannot be uninstalled, and do
 * not need a `LoadedPlugin` entry. The plugin tab machinery still applies, so
 * they get a normal tab, layout entry and backend sync like any other plugin
 * page.
 */
export const PLUGIN_MARKET_ID = 'plugin-market'

/**
 * Installed plugins that are managed from Settings and should stay out of the
 * toolbar quick-launch menu. `builtin-keyboard`'s page only points at
 * Settings → Keyboard, so listing it next to real plugin pages is noise.
 */
export const HIDDEN_TOOLBAR_PLUGIN_IDS: readonly string[] = ['builtin-keyboard']

/** Whether `pluginId` is a host-owned page rather than an installed plugin. */
export function hasHostPluginView(pluginId: string): boolean {
  return pluginId === PLUGIN_MARKET_ID || HIDDEN_TOOLBAR_PLUGIN_IDS.includes(pluginId)
}
