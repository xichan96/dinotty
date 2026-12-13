import { pluginEntryText, pluginManifest, pluginProcessStopScope } from '../../api/plugins'
import { KEYBOARD_API_VERSION } from '../../keyboard/createKeyboardContext'
import { usePluginMonitorStore } from '../../stores/pluginMonitor'
import { usePluginOverlaysStore } from '../../stores/pluginOverlays'
import { createPluginContext } from './pluginContext'
import {
  loadedPlugins,
  pluginCommands,
  pluginQuickPicks,
  pluginWatchSockets,
  removePluginCSS,
} from './pluginLoaderState'
import { useKeyboardProviders } from '../keyboard/useKeyboardProviders'
import type { LoadedPlugin, PluginExports, PluginManifest, PluginModule } from './pluginLoaderTypes'

// Bypass Vite's static analysis of import()

const dynamicImport: (url: string) => Promise<any> = new Function('url', 'return import(url)') as (
  url: string
) => Promise<any>

/**
 * Resolve a keyboard contribution id, enforcing it matches the plugin's own
 * manifest id (keyboard-plugin-design.md §三 Phase 3). A keyboard provider is
 * the plugin's own surface; allowing a contribution to register under another
 * id would let one plugin hijack builtin-keyboard or system. Exported for
 * contract tests.
 */
export function resolveKeyboardContributionId(
  pluginId: string,
  contributionId: string | undefined
): string {
  const id = contributionId ?? pluginId
  if (id !== pluginId) {
    throw new Error(`keyboard contribution id '${id}' must match plugin id '${pluginId}'`)
  }
  return id
}

// ─── Plugin Load / Unload (module scope) ─────────────────────────────────────

export async function loadPlugin(id: string): Promise<LoadedPlugin> {
  // 1. Fetch manifest
  const manifest = (await pluginManifest(id)) as PluginManifest

  // Keyboard contract: the manifest declares the KeyboardContext.version the
  // plugin requires; the host only loads contributions it can serve.
  if (manifest.keyboardApiVersion != null && manifest.keyboardApiVersion > KEYBOARD_API_VERSION) {
    throw new Error(
      `Plugin ${id}: keyboardApiVersion ${manifest.keyboardApiVersion} is newer than host ${KEYBOARD_API_VERSION}`
    )
  }

  // 2. Fetch main.js via authFetch (includes auth token) then import from blob URL
  const entry = manifest.entry || './main.js'
  const jsContent = await pluginEntryText(id, entry)
  const blob = new Blob([jsContent], { type: 'application/javascript' })
  const blobUrl = URL.createObjectURL(blob)
  let mod: PluginModule
  try {
    mod = await dynamicImport(blobUrl)
  } catch (e: any) {
    URL.revokeObjectURL(blobUrl)
    throw Object.assign(new Error(`Plugin ${id}: failed to load ${entry}: ${e.message}`), {
      cause: e,
    })
  } finally {
    URL.revokeObjectURL(blobUrl)
  }

  if (typeof mod.activate !== 'function') {
    throw new Error(`Plugin ${id}: main.js must export activate(context)`)
  }

  // 3. Load optional CSS (fetched through the API layer, then injected)
  if (manifest.styles) {
    try {
      const cssText = await pluginEntryText(id, manifest.styles)
      const globalSelectorRe = /(?:^|,)\s*(html|body|:root|\*)\s*[{,]/gm
      const offenders = new Set<string>()
      let m: RegExpExecArray | null
      while ((m = globalSelectorRe.exec(cssText)) !== null) {
        offenders.add(m[1])
      }
      if (offenders.size > 0) {
        console.warn(
          `[plugin ${id}] CSS uses global selector(s): ${[...offenders].join(', ')}. ` +
            `Scope to \`.plugin-host-${id}\` to avoid polluting the host UI.`
        )
      }
      const styleEl = document.createElement('style')
      styleEl.textContent = cssText
      styleEl.dataset.pluginId = id
      document.head.appendChild(styleEl)
    } catch (e) {
      console.error(`[plugin] loadPlugin(${id}): CSS fetch failed:`, e)
    }
  }

  // 4. Activate
  const context = createPluginContext(id)
  let exports: PluginExports | null = null
  try {
    const ACTIVATE_TIMEOUT_MS = 10_000
    const result = await Promise.race([
      mod.activate(context),
      new Promise<never>((_, reject) =>
        setTimeout(
          () => reject(new Error(`activate() timed out after ${ACTIVATE_TIMEOUT_MS}ms`)),
          ACTIVATE_TIMEOUT_MS
        )
      ),
    ])
    exports = (result as PluginExports) || null
  } catch (e: any) {
    // Roll back side effects injected before activate() (CSS, commands, quickPicks)
    removePluginCSS(id)
    for (const [cmdId, entry] of pluginCommands) {
      if (entry.pluginId === id) pluginCommands.delete(cmdId)
    }
    for (const [qpId, entry] of pluginQuickPicks) {
      if (entry.pluginId === id) pluginQuickPicks.delete(qpId)
    }
    throw Object.assign(new Error(`Plugin ${id}: activate() threw: ${e.message}`), { cause: e })
  }

  // 5. Register monitor series contributions
  if (exports?.monitor?.series?.length) {
    usePluginMonitorStore().register(id, exports.monitor.series)
  }

  // 5a. Register overlay contributions into the host floating layer. Overlay ids
  // are recommended-not-enforced (band stacking = registration order).
  if (exports?.overlay?.length) {
    usePluginOverlaysStore().register(id, exports.overlay)
  }

  // 5b. Register keyboard provider contributions into the host registry.
  // The contribution id must be the plugin's own id (resolveKeyboardContributionId
  // throws otherwise), so a third-party plugin can never displace the bundled
  // builtin-keyboard or the host-frozen system provider.
  let keyboardContributionId: string | undefined
  if (exports?.keyboard?.component) {
    keyboardContributionId = resolveKeyboardContributionId(id, exports.keyboard.id)
    useKeyboardProviders().registerComponent(
      keyboardContributionId,
      'plugin',
      exports.keyboard.component,
      exports.keyboard.desiredHeight
    )
  }

  const plugin: LoadedPlugin = {
    id,
    manifest,
    module: mod,
    exports,
    state: 'active',
    keyboardContributionId,
  }
  loadedPlugins.set(id, plugin)
  return plugin
}

export async function unloadPlugin(id: string, options: { stopUiProcesses?: boolean } = {}) {
  const plugin = loadedPlugins.get(id)
  if (!plugin) return

  if (options.stopUiProcesses) {
    await pluginProcessStopScope(id, 'ui')
  }

  // Unregister monitor series first so sampling stops touching plugin state
  usePluginMonitorStore().unregister(id)

  // Drop the plugin's overlays from the host layer.
  usePluginOverlaysStore().unregister(id)

  // Detach any keyboard provider component; host-registered providers keep
  // their entry so the in-core fallback resumes.
  if (plugin.keyboardContributionId) {
    useKeyboardProviders().unregisterComponent(plugin.keyboardContributionId)
  }

  try {
    plugin.module.deactivate?.()
  } catch {
    /* noop */
  }
  try {
    plugin.exports?.deactivate?.()
  } catch {
    /* noop */
  }
  try {
    plugin.exports?.dispose?.()
  } catch {
    /* noop */
  }

  // Clean up commands
  for (const [cmdId, entry] of pluginCommands) {
    if (entry.pluginId === id) pluginCommands.delete(cmdId)
  }

  // Clean up quick picks
  for (const [qpId, entry] of pluginQuickPicks) {
    if (entry.pluginId === id) pluginQuickPicks.delete(qpId)
  }

  // Close any lingering workspace watch WebSockets the plugin forgot to dispose
  const watchSockets = pluginWatchSockets.get(id)
  if (watchSockets) {
    for (const ws of watchSockets) {
      if (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING) {
        ws.close()
      }
    }
    pluginWatchSockets.delete(id)
  }

  removePluginCSS(id)
  loadedPlugins.delete(id)
}
