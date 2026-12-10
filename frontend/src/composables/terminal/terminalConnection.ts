// Terminal transport/WebSocket lifecycle: choose the transport, dial, dispatch
// server messages to one handler, reconnect with backoff, and expose send/close.
// Message semantics stay in useTerminal; this owns only the connection.
import { createTransport, type Transport } from '../app/useTransport'
import { wsUrl } from '../shared/apiBase'
import type { ClientMsg, ServerMsg } from '../../types/protocol'

export interface ConnectionHost {
  paneId: () => string
  forceWebSocket: () => boolean
  useTransport: () => boolean
  isDestroyed: () => boolean
  hasTerminal: () => boolean
  /** One connection established; the pane resets ownership and fits. */
  onConnected: () => void
  onDisconnected: () => void
  onServerMsg: (msg: ServerMsg) => void
  /** Register xterm onData once. */
  ensureOnData: () => void
  /** Server closed cleanly (session ended). */
  onCleanClose: () => void
  showReconnect: () => void
  hideOverlay: () => void
  logError: (message: string, cause?: unknown) => void
}

export class TerminalConnection {
  private transport: Transport | null = null
  private ws: WebSocket | null = null
  private transportConnected = false
  private reconnectAttempts = 0
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null

  constructor(private readonly host: ConnectionHost) {}

  get usesTransport(): boolean {
    return this.transport != null
  }

  get isTransportConnected(): boolean {
    return this.transportConnected
  }

  connect() {
    if (this.host.isDestroyed()) return
    if (this.host.useTransport()) this.connectViaTransport()
    else this.connectWebSocket()
  }

  private connectViaTransport() {
    this.transportConnected = false
    this.transport = createTransport(this.host.paneId(), undefined, {
      forceWebSocket: this.host.forceWebSocket(),
    })
    this.transport.onConnect(() => {
      this.transportConnected = true
      this.host.onConnected()
    })
    this.transport.onMessage((msg) => {
      if (this.host.isDestroyed() || !this.host.hasTerminal()) return
      this.host.onServerMsg(msg)
    })
    this.transport.onDisconnect(() => {
      this.transportConnected = false
      this.host.onDisconnected()
    })
    this.host.ensureOnData()
  }

  /** Browser/WebSocket path, also used when the transport chooses a socket. */
  connectWebSocket() {
    const url = wsUrl(`/ws?paneId=${encodeURIComponent(this.host.paneId())}`)
    this.ws = new WebSocket(url)
    this.ws.onopen = () => {
      this.reconnectAttempts = 0
      this.host.hideOverlay()
      this.host.onConnected()
    }
    this.ws.onmessage = (e) => {
      if (this.host.isDestroyed() || !this.host.hasTerminal()) return
      let msg: ServerMsg
      try {
        msg = JSON.parse(e.data)
      } catch {
        return
      }
      if (msg.type === 'reconnected') {
        this.reconnectAttempts = 0
        this.host.hideOverlay()
      }
      this.host.onServerMsg(msg)
    }
    this.ws.onclose = (e) => {
      if (this.host.isDestroyed()) return
      this.host.onDisconnected()
      if (e.code === 1000) this.host.onCleanClose()
      else this.scheduleReconnect()
    }
    this.ws.onerror = (e) => {
      this.host.logError(`WS error: pane=${this.host.paneId()}`, e)
    }
    this.host.ensureOnData()
  }

  send(msg: ClientMsg): void | Promise<void> {
    if (this.transport) {
      return this.transport.send(msg)
    }
    if (this.ws && this.ws.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify(msg))
    }
  }

  private scheduleReconnect() {
    if (this.host.isDestroyed()) return
    const delay = Math.min(1000 * Math.pow(2, this.reconnectAttempts), 30000)
    this.reconnectAttempts++
    this.host.showReconnect()
    this.reconnectTimer = setTimeout(() => this.connectWebSocket(), delay)
  }

  /** Close the active transport/socket (session error or destroy). */
  disconnect() {
    this.transport?.disconnect()
    this.ws?.close(1000)
  }

  dispose() {
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer)
      this.reconnectTimer = null
    }
    this.disconnect()
    this.transport = null
    this.ws = null
  }
}
