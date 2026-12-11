/** One row in the plugin list pane, built from a market or installed entry. */
export interface PluginListItem {
  id: string
  name: string
  icon?: string
  version: string
  description?: string
  author?: string
  category?: string
  installed: boolean
  installedVersion?: string
  hasUpdate: boolean
  compatible: boolean
  isDevLink: boolean
  state?: string
  error?: string
}
