import { computed } from 'vue'
import { getApiBase } from '../shared/apiBase'
import { fetchInstalledPlugins } from '../../api/plugins'
import { createPluginContext } from './pluginContext'
import { loadPlugin, unloadPlugin } from './pluginLifecycle'
import { loadedPlugins, pluginCommands, pluginQuickPicks } from './pluginLoaderState'
import type { PluginContext, PluginManifest, QuickPickOptions } from './pluginLoaderTypes'

export { loadedPlugins } from './pluginLoaderState'
export { loadPlugin, resolveKeyboardContributionId, unloadPlugin } from './pluginLifecycle'
export type {
  Disposable,
  LoadedPlugin,
  PluginContext,
  PluginExports,
  PluginLocale,
  PluginManifest,
  PluginModule,
  ProcessHandle,
  ProcessInfo,
  QuickPickItem,
  QuickPickOptions,
} from './pluginLoaderTypes'

// ─── Hot-reload handler (called from App.vue sync WS) ───────────────────────

let reloadTimer: ReturnType<typeof setTimeout> | null = null
const pendingReloads = new Map<string, string>()

export async function handlePluginChanged(pluginId: string, change: string) {
  // Debounce: collect events for 300ms, then batch-process
  pendingReloads.set(pluginId, change)
  if (reloadTimer) clearTimeout(reloadTimer)
  reloadTimer = setTimeout(async () => {
    const tasks = Array.from(pendingReloads.entries())
    pendingReloads.clear()
    for (const [id, ch] of tasks) {
      try {
        if (ch === 'deleted') {
          await unloadPlugin(id, { stopUiProcesses: true })
        } else {
          await unloadPlugin(id, { stopUiProcesses: true })
          await usePluginLoader().loadAll()
        }
      } catch (e: any) {
        console.error(`[plugin] hot-reload failed for ${id}:`, e.message)
      }
    }
  }, 300)
}

// ─── Loader Composable ───────────────────────────────────────────────────────

export function usePluginLoader() {
  async function loadAll() {
    try {
      await getApiBase()
      let fetched: unknown
      try {
        fetched = await fetchInstalledPlugins()
      } catch (e) {
        console.warn('[plugin] GET /api/plugins failed:', e)
        return
      }
      const installed = fetched as Array<{
        manifest: PluginManifest
        isDevLink?: boolean
        state?: string
        error?: string
      }>

      for (const item of installed) {
        const id = item.manifest.id
        const existing = loadedPlugins.get(id)
        if (item.state && item.state !== 'active') {
          if (existing?.state === 'active') {
            await unloadPlugin(id, { stopUiProcesses: true })
          }
          loadedPlugins.set(id, {
            id,
            manifest: item.manifest,
            module: {
              activate() {
                return {}
              },
            },
            exports: null,
            state: 'error',
            error: item.error || 'Plugin is not compatible with this host',
            isDevLink: item.isDevLink,
          })
          continue
        }
        if (existing?.state === 'active') {
          existing.manifest = item.manifest
          existing.isDevLink = item.isDevLink
          continue
        }
        if (existing) await unloadPlugin(id)
        try {
          await loadPlugin(id)
          const lp = loadedPlugins.get(id)
          if (lp) lp.isDevLink = item.isDevLink
        } catch (e: any) {
          console.error(`[plugin] loadAll: failed ${id}:`, e.message)
          loadedPlugins.set(id, {
            id,
            manifest: item.manifest,
            module: {
              activate() {
                return {}
              },
            },
            exports: null,
            state: 'error',
            error: e.message,
            isDevLink: item.isDevLink,
          })
        }
      }
    } catch (e: any) {
      console.error('[plugin] failed to load plugins:', e.message)
    }
  }

  function getPluginContext(pluginId: string): PluginContext {
    return createPluginContext(pluginId)
  }

  const allCommands = computed(() => {
    const result: Array<{ id: string; pluginId: string; handler: () => void }> = []
    for (const [id, { pluginId, handler }] of pluginCommands) {
      const plugin = loadedPlugins.get(pluginId)
      if (plugin?.state === 'active') {
        result.push({ id, pluginId, handler })
      }
    }
    return result
  })

  const allQuickPicks = computed(() => {
    const result: Array<{ id: string; pluginId: string; options: QuickPickOptions }> = []
    for (const [id, { pluginId, options }] of pluginQuickPicks) {
      const plugin = loadedPlugins.get(pluginId)
      if (plugin?.state === 'active') {
        result.push({ id, pluginId, options })
      }
    }
    return result
  })

  const pluginList = computed(() => {
    return Array.from(loadedPlugins.values())
      .map((p) => ({
        id: p.id,
        name: p.manifest.name,
        description: p.manifest.description,
        icon: p.manifest.icon,
        state: p.state,
        isDevLink: p.isDevLink,
        category: p.manifest.category,
        showInToolbar: p.manifest.showInToolbar,
      }))
      .sort((a, b) => a.name.localeCompare(b.name))
  })

  return {
    loadedPlugins,
    loadPlugin,
    unloadPlugin,
    loadAll,
    allCommands,
    allQuickPicks,
    getPluginContext,
    pluginList,
  }
}
