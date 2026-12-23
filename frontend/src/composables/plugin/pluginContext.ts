import { reactive, ref, computed, watch, onMounted, onUnmounted, h } from 'vue'
import { getApiBase } from '../shared/apiBase'
import {
  pluginAssetUrl,
  pluginCryptoHash,
  pluginCryptoHmac,
  pluginExec,
  pluginFetchAsset,
  pluginProcessList,
  pluginProcessStart,
  pluginProcessStop,
  pluginProcessStopAll,
  pluginSpawnUrl,
  pluginStorageDelete,
  pluginStorageGet,
  pluginStorageList,
  pluginStorageSet,
  pluginWorkspaceDelete,
  pluginWorkspaceMkdir,
  pluginWorkspaceMove,
  pluginWorkspaceReadDir,
  pluginWorkspaceReadFile,
  pluginWorkspaceRename,
  pluginWorkspaceStat,
  pluginWorkspaceWatchUrl,
  pluginWorkspaceWriteFile,
} from '../../api/plugins'
import { subscribe as eventSubscribe, emit as eventEmit } from '../app/useEventBridge'
import {
  deleteWorkflowRun,
  focusWorkflowPane,
  getWorkflowRun,
  listWorkflowRuns,
  reopenWorkflowPane,
} from '../../api/workflows'
import type { SyncEvent } from '../../types/protocol'
import { useI18n } from '../settings/useI18n'
import { pluginCommands, pluginQuickPicks, pluginWatchSockets } from './pluginLoaderState'
import type { PluginContext, ProcessInfo } from './pluginLoaderTypes'

// ─── Window API Injection Points ──────────────────────────────────────────────

declare global {
  interface Window {
    __dinotty_terminal_api?: PluginContext['terminal']
    __dinotty_ui_notify?: PluginContext['ui']['notify']
    __dinotty_ui_confirm?: PluginContext['ui']['confirm']
    __dinotty_open_plugin?: (pluginId: string, mode?: 'tab' | 'floating' | 'pane') => void
    __dinotty_settings_listener?: PluginContext['settings']['onDidChange']
    // Test hooks for P3 verification (focusActive + isComposing guard).
    __dinotty_test_focus_active?: () => void
    __dinotty_test_is_composing?: (paneId: string) => boolean
  }
}

// ─── Binary helpers for ctx.crypto ──────────────────────────────────────────

function toBytes(data: string | Uint8Array): Uint8Array {
  if (typeof data === 'string') return new TextEncoder().encode(data)
  return data
}

function bytesToBase64(bytes: Uint8Array): string {
  let bin = ''
  const chunk = 0x8000
  for (let i = 0; i < bytes.length; i += chunk) {
    bin += String.fromCharCode(...bytes.subarray(i, i + chunk))
  }
  return btoa(bin)
}

function base64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64)
  const out = new Uint8Array(bin.length)
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i)
  return out
}

// ─── Plugin Context Factory (module scope) ───────────────────────────────────

export function createPluginContext(pluginId: string): PluginContext {
  const { locale } = useI18n()
  const exec: PluginContext['exec'] = {
    async run(args, options) {
      return pluginExec<{ code: number; stdout: string; stderr: string }>(pluginId, args, options)
    },
    async spawn(args, options) {
      // `wsUrl()` needs the Tauri origin cached, so prime it first; the browser
      // resolves immediately (see the contract on `wsUrl` in `apiBase.ts`).
      await getApiBase()
      const ws = new WebSocket(pluginSpawnUrl(pluginId, args, options))
      let stdoutCtrl: ReadableStreamDefaultController<string>
      let stderrCtrl: ReadableStreamDefaultController<string>

      const stdout = new ReadableStream<string>({
        start(controller) {
          stdoutCtrl = controller
        },
      })
      const stderr = new ReadableStream<string>({
        start(controller) {
          stderrCtrl = controller
        },
      })

      const closeStreams = () => {
        try {
          stdoutCtrl.close()
        } catch {
          /* noop */
        }
        try {
          stderrCtrl.close()
        } catch {
          /* noop */
        }
      }

      ws.onmessage = (e) => {
        const msg = JSON.parse(e.data)
        if (msg.type === 'stdout') stdoutCtrl.enqueue(msg.data)
        if (msg.type === 'stderr') stderrCtrl.enqueue(msg.data)
        if (msg.type === 'done') closeStreams()
      }
      ws.onclose = closeStreams
      ws.onerror = closeStreams

      // The socket buffers outbound data while CONNECTING, so the streams are
      // returned immediately and callers keep their existing `.stdout` shape.
      return { stdout, stderr, kill: () => ws.close() }
    },
  }

  const process: PluginContext['process'] = {
    async start(args, options) {
      const data = await pluginProcessStart(pluginId, args, options)
      return {
        // Generated responses serialize `exit_code: null`; the plugin-facing
        // type keeps the optional form it has always exposed.
        info: data as unknown as ProcessInfo,
        stop: () => pluginProcessStop(pluginId, data.pid),
      }
    },
    async list() {
      return (await pluginProcessList(pluginId)) as unknown as ProcessInfo[]
    },
    async stop(pid) {
      return pluginProcessStop(pluginId, pid)
    },
    async stopAll() {
      return pluginProcessStopAll(pluginId)
    },
  }

  const storage: PluginContext['storage'] = {
    async get(key) {
      return pluginStorageGet(pluginId, key)
    },
    async set(key, value) {
      return pluginStorageSet(pluginId, key, value)
    },
    async delete(key) {
      return pluginStorageDelete(pluginId, key)
    },
    async list() {
      return pluginStorageList(pluginId)
    },
  }

  const workspace: PluginContext['workspace'] = {
    async readDir(path) {
      return pluginWorkspaceReadDir(pluginId, path)
    },
    async readFile(path) {
      return (await pluginWorkspaceReadFile(pluginId, path)) as unknown as {
        kind: string
        content: string | null
        truncated: boolean
        language: string | null
      }
    },
    async writeFile(path, content) {
      return pluginWorkspaceWriteFile(pluginId, path, content)
    },
    async stat(path) {
      return (await pluginWorkspaceStat(pluginId, path)) as {
        size: number
        is_dir: boolean
        modified: number | null
      }
    },
    async watch(path, cb) {
      await getApiBase()
      const ws = new WebSocket(pluginWorkspaceWatchUrl(pluginId, path))
      let sockets = pluginWatchSockets.get(pluginId)
      if (!sockets) {
        sockets = new Set()
        pluginWatchSockets.set(pluginId, sockets)
      }
      sockets.add(ws)
      ws.onmessage = (ev) => {
        try {
          cb(JSON.parse(ev.data))
        } catch {
          /* ignore malformed */
        }
      }
      ws.onclose = () => {
        sockets?.delete(ws)
      }
      return {
        dispose: () => {
          if (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING) {
            ws.close()
          }
          sockets?.delete(ws)
        },
      }
    },
    async mkdir(path) {
      return pluginWorkspaceMkdir(pluginId, path)
    },
    async delete(path) {
      return pluginWorkspaceDelete(pluginId, path)
    },
    async rename(path, newName) {
      return pluginWorkspaceRename(pluginId, path, newName)
    },
    async move(src, dest) {
      return pluginWorkspaceMove(pluginId, src, dest)
    },
  }

  const commands: PluginContext['commands'] = {
    register(id, handler) {
      pluginCommands.set(id, { pluginId, handler })
      return { dispose: () => pluginCommands.delete(id) }
    },
    registerQuickPick(id, options) {
      pluginQuickPicks.set(id, { pluginId, options })
      return { dispose: () => pluginQuickPicks.delete(id) }
    },
  }

  const crypto: PluginContext['crypto'] = {
    async hash(algorithm, data) {
      const bytes = await pluginCryptoHash(pluginId, algorithm, bytesToBase64(toBytes(data)))
      return base64ToBytes(bytes)
    },
    async hmac(algorithm, key, data) {
      const bytes = await pluginCryptoHmac(
        pluginId,
        algorithm,
        bytesToBase64(toBytes(key)),
        bytesToBase64(toBytes(data))
      )
      return base64ToBytes(bytes)
    },
    toHex(bytes) {
      let hex = ''
      for (let i = 0; i < bytes.length; i++) hex += bytes[i].toString(16).padStart(2, '0')
      return hex
    },
    fromHex(hex) {
      const clean = hex.length % 2 === 0 ? hex : hex.slice(0, -1)
      const out = new Uint8Array(clean.length / 2)
      for (let i = 0; i < out.length; i++) out[i] = parseInt(clean.substr(i * 2, 2), 16)
      return out
    },
  }

  const context: PluginContext = {
    reactive,
    ref,
    computed,
    watch,
    onMounted,
    onUnmounted,
    h,
    i18n: {
      getLocale: () => locale.value,
      onDidChangeLocale(callback) {
        const stop = watch(locale, (locale, previous) => {
          if (locale !== previous) callback(locale)
        })
        return { dispose: stop }
      },
    },
    exec,
    process,
    crypto,
    terminal: window.__dinotty_terminal_api ?? {
      send() {},
      activePaneId: () => null,
      onDidChangeActivePane: () => ({ dispose() {} }),
      activeCwd: () => null,
      listPanes: () => [],
      onOutput: () => ({ dispose() {} }),
      createTab: async () => '',
      createTerminalTab: async () => '',
      splitTerminalPane: async () => null,
    },
    settings: {
      get: () => (window as any).__dinotty_settings_data ?? {},
      onDidChange: window.__dinotty_settings_listener ?? (() => ({ dispose() {} })),
    },
    storage,
    commands,
    workspace,
    ui: {
      notify: window.__dinotty_ui_notify ?? (() => {}),
      confirm: window.__dinotty_ui_confirm ?? (async () => false),
    },
    open() {
      window.__dinotty_open_plugin?.(pluginId)
    },
    events: {
      subscribe: <T = unknown>(name: string, handler: (data: T, e: SyncEvent) => void) => {
        const unsubscribe = eventSubscribe(name, handler, { pluginId: pluginId })
        return { dispose: unsubscribe }
      },
      emit: (name: string, data: unknown, opts?: { target_plugin_id?: string }) =>
        eventEmit(name, data, { plugin_id: pluginId, ...opts }),
    },
    workflow: {
      listRuns: () => listWorkflowRuns(),
      getRun: (runId: string) => getWorkflowRun(runId),
      deleteRun: async (runId: string) => {
        await deleteWorkflowRun(runId)
      },
      focusPane: async (runId: string, paneId: string) => {
        await focusWorkflowPane(runId, paneId)
      },
      reopenPane: async (runId: string, paneId: string) => {
        await reopenWorkflowPane(runId, paneId)
      },
    },
    assetUrl(relativePath: string): string {
      return pluginAssetUrl(pluginId, relativePath)
    },
    async fetchAsset(relativePath: string, init?: RequestInit): Promise<Response> {
      return pluginFetchAsset(pluginId, relativePath, init)
    },
  }

  return context
}
