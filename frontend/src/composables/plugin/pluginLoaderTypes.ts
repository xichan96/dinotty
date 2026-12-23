import { reactive, ref, computed, watch, onMounted, onUnmounted, h } from 'vue'
import type { Component } from 'vue'
import type { MonitorSeries } from '../../stores/pluginMonitor'
import type { SyncEvent } from '../../types/protocol'
import type { Locale } from '../settings/useI18n'
import type { KeyboardContribution, OverlayContribution } from '../../../../plugin-api/index'

// ─── Types ────────────────────────────────────────────────────────────────────

export interface PluginManifest {
  id: string
  name: string
  version: string
  minAppVersion?: string
  description?: string
  icon?: string
  entry?: string
  bin?: {
    mode: string
    entry?: string
    entries?: Record<string, string>
    lifecycle?: {
      scope?: 'ui' | 'host'
      stdinLease?: boolean
      shutdownDeadlineMs?: number
      forceKillAfterMs?: number
    }
  }
  commands?: Array<{ id: string; title: string }>
  styles?: string
  /** Required KeyboardContext.version for keyboard contributions. Host rejects higher versions. */
  keyboardApiVersion?: number
  permissions?: string[]
  category?: string
  targets?: string[]
  showInToolbar?: boolean
}

export interface Disposable {
  dispose(): void
}

export interface QuickPickItem {
  label: string
  detail?: string
  icon?: string
  action: () => void
}

export interface QuickPickOptions {
  title: string
  items: () => QuickPickItem[] | Promise<QuickPickItem[]>
}

// Mirrors `PluginLocale` in plugin-api/index.d.ts: a full BCP-47 tag, not a
// closed two-value union. `Locale` already carries the `(string & {})` arm.
export type PluginLocale = Locale

export interface PluginContext {
  reactive: typeof reactive
  ref: typeof ref
  computed: typeof computed
  watch: typeof watch
  onMounted: typeof onMounted
  onUnmounted: typeof onUnmounted
  h: typeof h

  i18n: {
    getLocale(): PluginLocale
    onDidChangeLocale(callback: (locale: PluginLocale) => void): Disposable
  }

  exec: {
    run(
      args: string[],
      options?: { cwd?: string; env?: Record<string, string>; timeout?: number }
    ): Promise<{ code: number; stdout: string; stderr: string }>
    /** The socket is dialled asynchronously (the server origin is not known
     *  synchronously); the returned streams buffer until it is up. */
    spawn(
      args: string[],
      options?: { cwd?: string; env?: Record<string, string> }
    ): Promise<{ stdout: ReadableStream<string>; stderr: ReadableStream<string>; kill(): void }>
  }

  terminal: {
    send(paneId: string, data: string): void
    activePaneId(): string | null
    /** 订阅当前聚焦 pane 变化（paneId 变化即回调，替代轮询 activePaneId()）。
     *  keyboard-plugin-design.md §三 B，Phase 2。 */
    onDidChangeActivePane(callback: (paneId: string | null) => void): Disposable
    /** Returns the active terminal tab's cwd, or the last known terminal cwd,
     *  or the active workspace path. null if none are available. */
    activeCwd(): string | null
    listPanes(): Array<{ id: string; title: string; active: boolean }>
    onOutput(callback: (paneId: string, data: string) => void): Disposable
    createTab(command?: string): Promise<string>
    /** Open a terminal tab in cwd and execute argv directly, without an intermediary shell. */
    createTerminalTab(opts: { cwd: string; argv: string[]; title?: string }): Promise<string>
    /** Split the active terminal pane. Returns the new pane id, or null if no
     *  terminal tab is active. */
    splitTerminalPane(opts?: {
      direction?: 'horizontal' | 'vertical'
      cwd?: string
    }): Promise<string | null>
  }

  settings: {
    get(): Record<string, any>
    onDidChange(callback: (settings: Record<string, any>) => void): Disposable
  }

  storage: {
    get(key: string): Promise<any>
    set(key: string, value: any): Promise<void>
    delete(key: string): Promise<void>
    list(): Promise<string[]>
  }

  commands: {
    register(id: string, handler: () => void): Disposable
    registerQuickPick(id: string, options: QuickPickOptions): Disposable
  }

  ui: {
    notify(message: string, level?: 'info' | 'warn' | 'error', title?: string): void
    confirm(message: string): Promise<boolean>
  }

  /** Open this plugin's tab in the UI */
  open(): void

  process: {
    start(
      args: string[],
      options?: { cwd?: string; env?: Record<string, string> }
    ): Promise<ProcessHandle>
    list(): Promise<ProcessInfo[]>
    stop(pid: number): Promise<void>
    stopAll(): Promise<void>
  }

  /**
   * Cryptographic helpers backed by the server. Use these instead of
   * `crypto.subtle` so plugins keep working in non-secure HTTP contexts
   * (e.g. `http://192.168.x.x`) where Web Crypto is unavailable.
   */
  crypto: {
    hash(
      algorithm: 'sha1' | 'sha256' | 'sha384' | 'sha512' | 'md5',
      data: string | Uint8Array
    ): Promise<Uint8Array>
    hmac(
      algorithm: 'sha1' | 'sha256' | 'sha384' | 'sha512' | 'md5',
      key: Uint8Array | string,
      data: string | Uint8Array
    ): Promise<Uint8Array>
    toHex(bytes: Uint8Array): string
    fromHex(hex: string): Uint8Array
  }

  events: {
    subscribe<T = unknown>(eventName: string, handler: (data: T, e: SyncEvent) => void): Disposable
    emit(eventName: string, data: unknown, opts?: { target_plugin_id?: string }): void
  }

  workflow: {
    listRuns(): Promise<any[]>
    getRun(runId: string): Promise<any>
    deleteRun(runId: string): Promise<void>
    focusPane(runId: string, paneId: string): Promise<void>
    reopenPane(runId: string, paneId: string): Promise<void>
  }

  workspace: {
    readDir(path: string): Promise<{
      path: string
      entries: Array<{ name: string; is_dir: boolean; size: number }>
    }>
    readFile(path: string): Promise<{
      kind: string
      content: string | null
      truncated: boolean
      language: string | null
    }>
    writeFile(path: string, content: string): Promise<void>
    stat(path: string): Promise<{
      size: number
      is_dir: boolean
      modified: number | null
    }>
    /** The socket is dialled asynchronously (the server origin is not known
     *  synchronously); the returned handle is usable straight away. */
    watch(
      path: string,
      cb: (event: {
        type: 'file_event' | 'error'
        path?: string
        kind?: string
        message?: string
      }) => void
    ): Promise<Disposable>
    mkdir(path: string): Promise<void>
    delete(path: string): Promise<void>
    rename(path: string, newName: string): Promise<void>
    move(src: string, dest: string): Promise<void>
  }

  /** 获取插件资源的 HTTP URL（不含认证信息，认证由调用方处理）
   *  @param relativePath 相对于插件目录的路径，如 './vendor/lib.js'
   *  @returns 完整 HTTP URL，路径段已 encodeURIComponent
   */
  assetUrl(relativePath: string): string

  /** 以当前认证身份请求插件资源，返回 Response。
   *  浏览器模式自动带 cookie；Tauri 模式走 tauri_fetch 带 Bearer。
   *  用于 vendor JS 等需要 header 认证的场景；JSON/图片可直接用 fetch(ctx.assetUrl(path))。
   */
  fetchAsset(relativePath: string, init?: RequestInit): Promise<Response>
}

export interface ProcessInfo {
  pid: number
  command: string
  args: string[]
  state: 'running' | 'exited'
  exitCode?: number
}

export interface ProcessHandle {
  info: ProcessInfo
  stop(): Promise<void>
}

export interface PluginExports {
  component?: Component
  dispose?: () => void
  deactivate?: () => void
  monitor?: { series: MonitorSeries[] }
  /** 键盘 provider 贡献点（渲染进宿主预留 band） */
  keyboard?: KeyboardContribution
  /** 全局浮层贡献点（渲染进宿主 fixed overlay layer，#app-root 之外） */
  overlay?: OverlayContribution[]
}

export interface PluginModule {
  activate(context: PluginContext): PluginExports | void | Promise<PluginExports | void>
  deactivate?: () => void
}

export interface LoadedPlugin {
  id: string
  manifest: PluginManifest
  module: PluginModule
  exports: PluginExports | null
  state: 'active' | 'error'
  error?: string
  isDevLink?: boolean
  /** Resolved keyboard contribution id (manifest id when exports.keyboard.id is
   *  omitted); stored at registration so unload detaches the same entry. */
  keyboardContributionId?: string
}
