import type { ClientMsg, ServerMsg } from '../../types/protocol'
import { wsUrl } from '../shared/apiBase'
import { isLocalActive } from '../remote/activeServer'

export interface Transport {
  send(msg: ClientMsg): void | Promise<void>
  onMessage(handler: (msg: ServerMsg) => void): void
  onConnect(handler: () => void): void
  onDisconnect(handler: () => void): void
  disconnect(): void
}

export function isTauri(): boolean {
  const w = window as any
  const hasIpc = !!(w.__TAURI_INTERNALS__?.invoke || w.__TAURI__?.core?.invoke)
  if (!hasIpc) return false
  // Tauri injects its IPC bootstrap into every page the webview loads,
  // including remotely-served ones (e.g. the Android thin client pointed at a
  // Dinotty server). Tauri mode is only valid on the app's own bundled/dev
  // origins; a remote origin must use browser mode (cookies + WebSocket) —
  // its host has none of the desktop IPC commands.
  const { protocol, hostname } = location
  return (
    protocol === 'tauri:' ||
    hostname === 'tauri.localhost' ||
    hostname === 'localhost' ||
    hostname === '127.0.0.1'
  )
}

export function tauriInvoke(cmd: string, args?: Record<string, unknown>): Promise<unknown> {
  const tauri = (window as any).__TAURI__
  const invoke =
    tauri?.core?.invoke ??
    ((c: string, a?: object) => (window as any).__TAURI_INTERNALS__.invoke(c, a ?? {}))
  return invoke(cmd, args ?? {})
}

export class WebSocketTransport implements Transport {
  private ws: WebSocket | null = null
  private _messageHandler: ((msg: ServerMsg) => void) | null = null
  private _connectHandler: (() => void) | null = null
  private _disconnectHandler: (() => void) | null = null
  private _destroyed = false
  private _reconnectAttempts = 0
  private _reconnectTimer: ReturnType<typeof setTimeout> | null = null

  constructor(
    private paneId: string,
    private host?: string
  ) {
    this._connect()
  }

  send(msg: ClientMsg) {
    if (this.ws && this.ws.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify(msg))
    }
  }

  onMessage(handler: (msg: ServerMsg) => void) {
    this._messageHandler = handler
  }

  onConnect(handler: () => void) {
    this._connectHandler = handler
  }

  onDisconnect(handler: () => void) {
    this._disconnectHandler = handler
  }

  disconnect() {
    this._destroyed = true
    if (this._reconnectTimer) clearTimeout(this._reconnectTimer)
    if (this.ws) {
      this.ws.close(1000)
      this.ws = null
    }
  }

  private _connect() {
    if (this.host) {
      // Explicit host override (tests, embedded use): build the URL directly.
      const proto = location.protocol === 'https:' ? 'wss:' : 'ws:'
      this.ws = new WebSocket(`${proto}//${this.host}/ws?paneId=${encodeURIComponent(this.paneId)}`)
    } else {
      this.ws = new WebSocket(wsUrl(`/ws?paneId=${encodeURIComponent(this.paneId)}`))
    }

    this.ws.onopen = () => {
      this._reconnectAttempts = 0
      this._connectHandler?.()
    }

    this.ws.onmessage = (e) => {
      try {
        const msg: ServerMsg = JSON.parse(e.data)
        this._messageHandler?.(msg)
      } catch {}
    }

    this.ws.onclose = (e) => {
      if (this._destroyed) return
      this._disconnectHandler?.()
      if (e.code !== 1000) {
        this._scheduleReconnect()
      }
    }

    this.ws.onerror = () => {}
  }

  private _scheduleReconnect() {
    if (this._destroyed) return
    const delay = Math.min(1000 * Math.pow(2, this._reconnectAttempts), 30000)
    this._reconnectAttempts++
    this._reconnectTimer = setTimeout(() => this._connect(), delay)
  }
}

export class TauriIpcTransport implements Transport {
  private _messageHandler: ((msg: ServerMsg) => void) | null = null
  private _connectHandler: (() => void) | null = null
  private _disconnectHandler: (() => void) | null = null
  private _unlistenFns: Array<() => void> = []
  private _destroyed = false

  constructor(private paneId: string) {
    void this._init()
  }

  private _invoke(cmd: string, args?: Record<string, unknown>): Promise<unknown> {
    return tauriInvoke(cmd, { paneId: this.paneId, ...args })
  }

  private async _registerListener(
    listen: (event: string, handler: (event: any) => void) => Promise<() => void>,
    event: string,
    handler: (event: any) => void
  ): Promise<boolean> {
    const unlisten = await listen(event, handler)
    if (this._destroyed) {
      unlisten()
      return false
    }
    this._unlistenFns.push(unlisten)
    return true
  }

  private async _init() {
    const tauri = (window as any).__TAURI__
    const listen = tauri?.event?.listen
    if (!listen) {
      console.error('Tauri event API missing; enable app.withGlobalTauri in tauri.conf.json')
      this._disconnectHandler?.()
      return
    }

    try {
      if (
        !(await this._registerListener(listen, 'pty-output', (e: any) => {
          if (e.payload.pane_id === this.paneId) {
            this._messageHandler?.({ type: 'output', data: e.payload.data })
          }
        }))
      )
        return
      if (
        !(await this._registerListener(listen, 'pty-reconnected', (e: any) => {
          const p = e.payload
          if (p.pane_id === this.paneId) {
            this._messageHandler?.({ type: 'reconnected', cols: p.cols, rows: p.rows })
          }
        }))
      )
        return
      if (
        !(await this._registerListener(listen, 'pty-resize', (e: any) => {
          const p = e.payload
          if (p.pane_id === this.paneId) {
            this._messageHandler?.({ type: 'resize', cols: p.cols, rows: p.rows })
          }
        }))
      )
        return
      if (
        !(await this._registerListener(listen, 'pty-exit', (e: any) => {
          if (e.payload.pane_id === this.paneId) {
            this._disconnectHandler?.()
          }
        }))
      )
        return
      if (
        !(await this._registerListener(listen, 'pty-sync', (e: any) => {
          if (e.payload.pane_id === this.paneId) {
            this._messageHandler?.({ type: e.payload.active ? 'sync_begin' : 'sync_end' })
          }
        }))
      )
        return
      if (
        !(await this._registerListener(listen, 'pty-replay-begin', (e: any) => {
          if (e.payload.pane_id === this.paneId) {
            this._messageHandler?.({
              type: 'replay_begin',
              cols: e.payload.cols,
              rows: e.payload.rows,
            })
          }
        }))
      )
        return
      if (
        !(await this._registerListener(listen, 'pty-replay-end', (e: any) => {
          if (e.payload.pane_id === this.paneId) {
            this._messageHandler?.({ type: 'replay_end' })
          }
        }))
      )
        return

      const shellType: string = (await this._invoke('pty_spawn')) as string
      if (this._destroyed) {
        void this._invoke('pty_detach').catch(() => {})
        return
      }
      this._connectHandler?.()
      this._messageHandler?.({ type: 'shell_info', shell_type: shellType })
    } catch (e) {
      if (this._destroyed) return
      console.error('pty_spawn failed:', e)
      const code =
        typeof e === 'object' && e !== null && 'code' in e
          ? String((e as { code: unknown }).code)
          : 'shell_unavailable'
      this._messageHandler?.({ type: 'session_error', code })
      this._disconnectHandler?.()
    }
  }

  send(msg: ClientMsg) {
    if (this._destroyed) return
    if (msg.type === 'input') {
      const invokePromise = this._invoke('pty_write', {
        data: msg.data,
        claimCols: msg.claim?.cols ?? null,
        claimRows: msg.claim?.rows ?? null,
      }) as Promise<void>
      void invokePromise.catch((err: unknown) => {
        const errStr = typeof err === 'string' ? err : String(err)
        if (errStr.includes('timeout') || errStr.includes('exited')) {
          this._disconnectHandler?.()
        }
      })
      return invokePromise
    } else if (msg.type === 'resize') {
      this._invoke('pty_resize', { cols: msg.cols, rows: msg.rows }).catch(() => {})
    } else if (msg.type === 'claim') {
      this._invoke('pty_claim', { cols: msg.cols, rows: msg.rows }).catch(() => {})
    } else if (msg.type === 'snapshot_request') {
      this._invoke('pty_snapshot_request', {
        cols: msg.cols,
        rows: msg.rows,
        claim: !!msg.claim,
      }).catch((err: unknown) => {
        console.error('pty_snapshot_request failed:', err)
      })
    }
  }

  onMessage(handler: (msg: ServerMsg) => void) {
    this._messageHandler = handler
  }

  onConnect(handler: () => void) {
    this._connectHandler = handler
  }

  onDisconnect(handler: () => void) {
    this._disconnectHandler = handler
  }

  disconnect() {
    if (this._destroyed) return
    this._destroyed = true
    void this._invoke('pty_detach').catch(() => {})
    for (const u of this._unlistenFns.splice(0)) {
      u()
    }
  }
}

/**
 * Transport for a terminal pane on the *active* server.
 *
 * `TauriIpcTransport` drives the embedded server in-process — `pty_spawn` always
 * opens a shell on **this** machine. That is only correct while the local server
 * is active: on a remote server it would silently spawn locally and the pane
 * would be talking to the wrong host. Remote panes must go over the hub relay
 * via `WebSocketTransport`.
 *
 * Precondition for the Tauri path: `getApiBase()` must have resolved, because
 * `wsUrl()` is synchronous and only then knows the embedded server's origin
 * (`apiBase.ts` `wsUrl`). Every pre-await caller is fine: `App.vue` awaits
 * `getApiBase()` (or `checkTokenConfigured()`) before the authenticated tree
 * mounts, and `createTransport` is only reached from a mounted `TerminalPane`.
 */
export interface TransportOptions {
  /**
   * Always use `WebSocketTransport`, even when Tauri IPC is available.
   *
   * Detached terminal windows must set this. `TauriIpcTransport` is
   * single-owner per pane — `pty_spawn` replaces any existing Tauri forwarder —
   * so a detached window sharing a pane with the main window over IPC would
   * kick the main window off its own session. The WebSocket path is already the
   * multi-client design (independent endpoints, output fan-out).
   */
  forceWebSocket?: boolean
}

export function createTransport(paneId: string, host?: string, opts?: TransportOptions): Transport {
  if (!opts?.forceWebSocket && isTauri() && isLocalActive()) {
    return new TauriIpcTransport(paneId)
  }
  return new WebSocketTransport(paneId, host)
}
