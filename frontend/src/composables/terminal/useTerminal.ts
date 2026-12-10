import { Terminal as XTerm } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import type { SearchAddon } from '@xterm/addon-search'
import type { ClientMsg, SizeClaim } from '../../types/protocol'
import { isTauri, type TransportOptions } from '../app/useTransport'
import { markOp, recordThrottled } from '../debug/useDebugRecorder'
import { onThemeChange } from '../settings/useSettings'
import {
  FONT_SIZE_MAX,
  FONT_SIZE_MIN,
  getEffectiveText,
  onEffectiveTextChange,
  resetOverride,
  setOverride,
} from '../settings/useDeviceTextSettings'
import { copyToClipboard } from '../../utils/clipboard'
import { setupTouchScroll } from '../../utils/touchScroll'
import {
  hasTouchHardware,
  isTerminalEditWithoutText,
  type MobileTerminalModifiers,
} from '../../utils/terminalInput'
import {
  installTrustedActivityTracker,
  hasRecentTrustedActivity,
  setActivePaneId,
  setSystemImeAuthorized,
  setKbTypingLock,
  isKbTypingLocked,
  configureMobileInputTextarea,
  configureAllMobileInputTextareas,
} from './terminalFocus'
export {
  setActivePaneId,
  setSystemImeAuthorized,
  setKbTypingLock,
  isKbTypingLocked,
  configureMobileInputTextarea,
  configureAllMobileInputTextareas,
}
import { createTerminalWheel, type TerminalWheel } from './useTerminalWheel'
import { buildTerminalAppearance, resolveTerminalFontFamily } from './terminalAppearance'
import { TerminalIme229 } from './terminalIme229'
import { TerminalTransactions } from './terminalTransactions'
import { TerminalWritePump } from './terminalWritePump'
import { installScrollPin } from './terminalScrollPin'
import { TerminalOwnership } from './terminalOwnership'
import { TerminalGrid } from './terminalGrid'
import { TerminalInput } from './terminalInput'
import { TerminalConnection } from './terminalConnection'
import { installTerminalKeyHandler } from './terminalKeyboard'
import { installTerminalAddons, registerOsc52Clipboard } from './terminalAddons'
import { attachImeHeuristic } from '../../utils/imeAnchor'
import { setupTerminalDrop } from './useTerminalDrop'
import type { TerminalFileTarget } from '../../utils/terminalFileLink'
import { createFilePathLinkProvider, createUrlLinkProvider } from './terminalLinkProviders'
import { readLogicalTerminalLine } from '../../utils/terminalLogicalLine'
import { createTerminalOverlay } from './useTerminalOverlay'
import { installTerminalTextareaHandlers } from './terminalTextareaHandlers'
import { dispatchTerminalServerMsg, type TerminalServerMsgDeps } from './terminalServerMsg'
import { isXtermMouseModeEnabled } from './terminalMouseMode'

// Re-export pure helpers so existing callers (App.vue, useTabLifecycle,
// useSplitPane, tests) don't need to update their import paths.
export {
  DEDUP_WINDOW_MS,
  applyAfterTerminalComposition,
  applyMobileTerminalModifiers,
  handleTerminalShortcutKeydown,
  isDuplicateOnData,
  isShiftSymbolChar,
  isSinglePrintableAscii,
  isSinglePrintableGrapheme,
  isTouchDevice,
  normalizeTerminalTextareaSelection,
  stripImeConfirmSpace,
  terminalTextareaEdit,
  terminalKeybindingMatches,
} from '../../utils/terminalInput'

// The link providers live in their own module; re-exported so existing
// callers (and tests) keep importing them from here.
export {
  createFilePathLinkProvider,
  createUrlLinkProvider,
  type FilePathLinkProviderCallbacks,
  type UrlLinkProviderCallbacks,
} from './terminalLinkProviders'

export class TerminalInstance {
  paneId: string
  xterm: XTerm | null = null
  fitAddon: FitAddon | null = null
  searchAddon: SearchAddon | null = null
  ws: WebSocket | null = null

  private _wrapper: HTMLElement | null = null
  private _destroyed = false
  private _sessionExited = false
  private _shellType: string | null = null
  sshHost: string | null = null // "user@host:port" for SSH tabs
  private _suppressTitleChange = false
  private _touchCleanup: (() => void) | null = null
  private _compositionCleanup: (() => void) | null = null
  // Pins the IME textarea/composition-view to Ink's inverse caret cell while
  // composing (Windows ConPTY cursor drift). Detached in destroy().
  private _imeAnchorDetach: { detach(): void } | null = null
  private _resizeObserver: ResizeObserver | null = null
  private _themeUnsub: (() => void) | null = null
  private _textUnsub: (() => void) | null = null
  private _inputTextarea: HTMLTextAreaElement | null = null
  private _composing = false
  private _ime229: TerminalIme229 | null = null
  touchMoved = false
  inTouchSelection = false
  selStartRow = 0
  selStartCol = 0
  private _visibilityHandler: (() => void) | null = null
  private _forceWebSocket = false
  private _wheel: TerminalWheel | null = null
  private _dropCleanup: (() => void) | null = null
  private _overlayCtl: ReturnType<typeof createTerminalOverlay> | null = null
  onFileUpload?: (files: File[]) => void

  onTitleChange: ((title: string) => void) | null = null
  onShellInfo: ((shell: string) => void) | null = null
  onConnect: (() => void) | null = null
  onDisconnect: (() => void) | null = null
  onFileClick: ((target: TerminalFileTarget, x?: number, y?: number) => void) | null = null
  onFileLinkHover: ((path: string | null) => void) | null = null
  onPreviewLink: ((url: string, x?: number, y?: number) => void) | null = null
  onPreviewLinkOpen: ((url: string) => void) | null = null
  onPreviewLinkHover: ((url: string | null) => void) | null = null
  onRawOutput: ((data: string) => void) | null = null
  onInput: ((data: string) => void) | null = null
  onSessionExit: (() => void) | null = null
  onReconnect: (() => void) | null = null

  constructor(paneId: string, opts?: TransportOptions) {
    this.paneId = paneId
    this._forceWebSocket = opts?.forceWebSocket ?? false
  }

  /** Lazily built so instances created via Object.create in tests still work. */
  private get ime229(): TerminalIme229 {
    if (!this._ime229) {
      this._ime229 = new TerminalIme229({
        textarea: () => this._inputTextarea,
        isComposing: () => this._composing,
        applicationCursorKeysMode: () => this.xterm?.modes.applicationCursorKeysMode ?? false,
        shouldDropEmptyKeyEdit: (data) =>
          hasTouchHardware() && !isTauri() && isTerminalEditWithoutText(data),
        emit: (data) => this._handleXtermData(data, true),
      })
    }
    return this._ime229
  }

  private _tx: TerminalTransactions | null = null

  /** Lazily built for the same Object.create test instances. */
  private get tx(): TerminalTransactions {
    if (!this._tx) {
      this._tx = new TerminalTransactions({
        enqueueWrite: (data) => this._enqueueWrite(data),
        scheduleSettleResize: () => this._scheduleSettleResize(),
        scheduleZeroSizeRetry: () => this.grid.scheduleZeroSizeRetry(),
        applyGrid: (cols, rows, reason) => this.grid.applyGrid(cols, rows, reason),
        paneVisible: () => this._paneVisible(),
        proposedGrid: () => {
          if (!this.xterm || !this.fitAddon || !this._wrapper) return null
          const rect = this._wrapper.getBoundingClientRect()
          if (rect.width <= 0 || rect.height <= 0) return null
          const proposed = this.fitAddon.proposeDimensions?.()
          return {
            cols: proposed?.cols ?? this.xterm.cols,
            rows: proposed?.rows ?? this.xterm.rows,
          }
        },
        snapshotGrid: () => {
          if (!this.xterm || !this.fitAddon || !this._wrapper) return null
          const rect = this._wrapper.getBoundingClientRect()
          if (rect.width === 0 || rect.height === 0) return null
          let cols = this.xterm.cols
          let rows = this.xterm.rows
          if (cols < 2 || rows < 2) {
            markOp('term.fit')
            try {
              this.fitAddon.fit()
              cols = this.xterm.cols
              rows = this.xterm.rows
            } catch {
              return null
            } finally {
              markOp('term.fit.done')
            }
          }
          return cols < 2 || rows < 2 ? null : { cols, rows }
        },
        sendSnapshot: (cols, rows, claim) => {
          try {
            void this.conn.send({ type: 'snapshot_request', cols, rows, claim })
            return true
          } catch {
            return false
          }
        },
        markOp,
        isDestroyed: () => this._destroyed,
        isOwner: () => this.own.isOwner,
        knownOwnerGrid: () => this.own.knownGrid,
        setKnownOwnerGrid: (cols, rows) => this.own.setKnownGrid(cols, rows),
        maybeSendClaim: () => this.own.maybeSend(),
      })
    }
    return this._tx
  }

  private _pump: TerminalWritePump | null = null

  private get pump(): TerminalWritePump {
    if (!this._pump) {
      this._pump = new TerminalWritePump({
        write: (data, done) => {
          try {
            this.xterm?.write(data, done)
          } catch (e) {
            console.error('[dinotty] xterm.write threw:', e)
            done()
          }
        },
        canWrite: () => this.xterm != null,
        atBottom: () => {
          const buf = this.xterm?.buffer.active
          return buf ? buf.viewportY >= buf.baseY : false
        },
        scrollToBottom: () => this.xterm?.scrollToBottom(),
        requestFrame: (cb) => requestAnimationFrame(cb),
        markOp,
      })
    }
    return this._pump
  }

  /** Compatibility shim for existing internal callers and tests. */
  private _enqueueWrite(data: string) {
    this.pump.enqueue(data)
  }

  private _own: TerminalOwnership | null = null

  private get own(): TerminalOwnership {
    if (!this._own) {
      this._own = new TerminalOwnership({
        send: (msg) => {
          try {
            void this.conn.send(msg)
            return true
          } catch {
            return false
          }
        },
        scheduleSettleResize: () => this._scheduleSettleResize(),
        transactionBusy: () => this.tx.snapshotPending || this.tx.active,
        claimDims: () => this._claimDims(),
        paneVisible: () => this._paneVisible(),
        isDestroyed: () => this._destroyed,
        sessionExited: () => this._sessionExited,
        paneId: () => this.paneId,
      })
    }
    return this._own
  }

  private _conn: TerminalConnection | null = null
  private _onDataRegistered = false

  private get conn(): TerminalConnection {
    if (!this._conn) {
      this._conn = new TerminalConnection({
        paneId: () => this.paneId,
        forceWebSocket: () => this._forceWebSocket,
        useTransport: () => isTauri(),
        isDestroyed: () => this._destroyed,
        hasTerminal: () => this.xterm != null,
        onConnected: () => {
          this.onConnect?.()
          this.own.resetForConnect()
          this.grid.doFitAndResize(true)
          this.grid.scheduleSettleResize()
        },
        onDisconnected: () => this.onDisconnect?.(),
        onServerMsg: (msg) => dispatchTerminalServerMsg(msg, this.msgDeps),
        ensureOnData: () => {
          if (this._onDataRegistered || !this.xterm) return
          this._onDataRegistered = true
          this.xterm.onData((d) => this._handleXtermData(d))
        },
        onCleanClose: () => this.xterm?.write('\r\n\x1b[2m[session ended]\x1b[0m\r\n'),
        showReconnect: () => this._overlayCtl?.showReconnect(),
        hideOverlay: () => this._overlayCtl?.hide(),
        logError: (message, cause) => console.error(`[TerminalInstance] ${message}`, cause),
      })
    }
    return this._conn
  }

  private _input: TerminalInput | null = null

  private get input(): TerminalInput {
    if (!this._input) {
      this._input = new TerminalInput({
        imeState: () => ({
          baselineActive: this.ime229.baselineActive,
          owner: this.ime229.owner,
          tailReplacement: this.ime229.tailReplacement,
        }),
        wheelBypassActive: () => this._wheel?.isBypassActive() ?? false,
        sessionExited: () => this._sessionExited,
        paneId: () => this.paneId,
        sendMsg: (msg) => {
          return this.conn.send(msg)
        },
        consumeClaim: () => this.own.consumeForInput(),
        onInput: (data) => this.onInput?.(data),
      })
    }
    return this._input
  }

  private _grid: TerminalGrid | null = null

  private get grid(): TerminalGrid {
    if (!this._grid) {
      this._grid = new TerminalGrid({
        xterm: () => this.xterm,
        fitAddon: () => this.fitAddon,
        wrapper: () => this._wrapper,
        ownership: () => this.own,
        transactions: () => this.tx,
        pump: () => this.pump,
        paneVisible: () => this._paneVisible(),
        isDestroyed: () => this._destroyed,
        isMouseModeEnabled: () => this.isMouseModeEnabled(),
        markOp,
        sendResize: (cols, rows) => this._sendResize(cols, rows),
      })
    }
    return this._grid
  }

  /** False for panes in an inactive tab (display:none) or a collapsed flex. */
  private _paneVisible(): boolean {
    if (!this._wrapper) return false
    const rect = this._wrapper.getBoundingClientRect()
    return rect.width > 0 && rect.height > 0
  }

  /** Native dimensions of this device, independent of the current xterm grid. */
  private _claimDims(): SizeClaim | null {
    if (!this.xterm || !this._paneVisible()) return null
    const proposed = this.fitAddon?.proposeDimensions?.()
    const cols = proposed?.cols ?? this.xterm.cols
    const rows = proposed?.rows ?? this.xterm.rows
    if (cols < 2 || rows < 2) return null
    return { cols, rows }
  }

  attach(wrapper: HTMLElement) {
    this._wrapper = wrapper

    const s = getComputedStyle(document.documentElement)
    const v = (name: string) => s.getPropertyValue(name).trim()

    const text = getEffectiveText()
    const appearance = buildTerminalAppearance(text, v)

    this.xterm = new XTerm({
      ...appearance,
      // The settings value is a plain string; xterm's union is narrower.
      cursorStyle: appearance.cursorStyle as any,
      allowProposedApi: true,
      linkHandler: {
        // OSC-8 hyperlinks only (provider-detected URLs use the link
        // provider below). Activation is a primary click by construction,
        // so it opens directly; right-clicks arrive via contextmenu.
        activate: (_event, text) => {
          const uri = text.startsWith('http') ? text : `http://${text}`
          if (this.onPreviewLinkOpen) {
            this.onPreviewLinkOpen(uri)
          } else {
            window.open(uri, '_blank')
          }
        },
      },
    })

    this.fitAddon = new FitAddon()
    this.xterm.loadAddon(this.fitAddon)

    this.xterm.open(wrapper)
    installScrollPin(this.xterm, this.pump)
    installTrustedActivityTracker()
    this.own.installTriggers(wrapper)

    // Anchor the IME preedit/candidate window to Ink's fake caret (a lone
    // inverse cell) instead of the hardware cursor, which Claude Code on
    // Windows ConPTY leaves at the right edge of the status row (#276).
    this._imeAnchorDetach = attachImeHeuristic(this.xterm)

    // Ctrl+Shift+C/V: Linux-style copy/paste (macOS uses Cmd+C/V natively)
    const xt = this.xterm
    xt.attachCustomKeyEventHandler(
      installTerminalKeyHandler(xt, {
        ime229: () => this.ime229,
        isComposing: () => this._composing,
        xterm: () => this.xterm,
        sendData: (data, force) => this.sendData(data, force),
      })
    )

    registerOsc52Clipboard(this.xterm)

    this.searchAddon = installTerminalAddons(this.xterm).searchAddon

    const textarea = wrapper.querySelector('.xterm-helper-textarea') as HTMLTextAreaElement | null
    this._inputTextarea = textarea
    if (textarea) {
      const cleanup = installTerminalTextareaHandlers(textarea, {
        ime: () => this.ime229,
        xterm: () => this.xterm,
        isComposing: () => this._composing,
        setComposing: (value) => {
          this._composing = value
        },
        sendData: (data) => this.sendData(data),
        resolveSym: (data, src, now) => this._resolveSym(data, src, now),
        emitInput: (data) => this._emitInput(data),
        clearSymCredits: () => this.input.clearSymCredits(),
      })
      const prevCleanup = this._compositionCleanup
      this._compositionCleanup = () => {
        cleanup()
        prevCleanup?.()
      }
    }

    // Register file path link provider
    this.xterm.registerLinkProvider(
      createFilePathLinkProvider({
        readLine: (bufferLineNumber) =>
          readLogicalTerminalLine(this.xterm!.buffer.active, bufferLineNumber, this.xterm!.cols),
        onOpen: (target, x, y) => {
          this.onFileClick?.(target, x, y)
        },
        onHover: (path) => {
          this.onFileLinkHover?.(path)
        },
      })
    )

    // Register URL link provider (all URL links open in the in-app preview)
    this.xterm.registerLinkProvider(
      createUrlLinkProvider({
        readLine: (bufferLineNumber) =>
          readLogicalTerminalLine(this.xterm!.buffer.active, bufferLineNumber, this.xterm!.cols),
        onOpen: (uri) => {
          if (this.onPreviewLinkOpen) {
            this.onPreviewLinkOpen(uri)
          } else {
            window.open(uri, '_blank')
          }
        },
        onMenu: (uri, x, y) => {
          if (this.onPreviewLink) {
            this.onPreviewLink(uri, x, y)
          } else {
            window.open(uri, '_blank')
          }
        },
        onHover: (uri) => {
          this.onPreviewLinkHover?.(uri)
        },
      })
    )

    // Sample a short settle series while the renderer and DOM layout converge.
    this.grid.scheduleSettleResize()

    this.xterm.onTitleChange((title) => {
      if (this._suppressTitleChange) return
      this.onTitleChange?.(title)
    })

    this.conn.connect()
    this._dropCleanup = setupTerminalDrop(wrapper, {
      sendData: (d, force) => this.sendData(d, force),
      onFileUpload: (files) => this.onFileUpload?.(files),
    })
    this._wheel = createTerminalWheel({
      getXterm: () => this.xterm,
      isMouseModeEnabled: () => this.isMouseModeEnabled(),
      getWritePinnedToBottom: () => this.pump.pinnedToBottom,
      setWritePinnedToBottom: (v) => {
        if (v) this.pump.pin()
        else this.pump.unpin()
      },
    })
    this._overlayCtl = createTerminalOverlay({
      getWrapper: () => this._wrapper,
      isSsh: () => this._shellType === 'ssh',
      getSshHost: () => this.sshHost,
      getOnReconnect: () => this.onReconnect,
    })
    this._touchCleanup = setupTouchScroll(wrapper, {
      getXterm: () => this.xterm,
      isInTouchSelection: () => this.inTouchSelection,
      setTouchMoved: (v) => {
        this.touchMoved = v
      },
      sendWheelEvent: (deltaY, clientX, clientY) =>
        this._wheel?.sendWheelEvent(deltaY, clientX, clientY),
    })
    this._wheel.setup()

    this._resizeObserver = new ResizeObserver(() => this._refit())
    this._resizeObserver.observe(wrapper)

    // Web fonts load asynchronously; if the terminal is fitted before the
    // font is ready, cellWidth is based on the fallback font (usually
    // narrower), so cols is overestimated and long lines overflow the
    // canvas. Refit once after fonts settle to correct cellWidth -> cols.
    if (typeof document !== 'undefined' && document.fonts) {
      document.fonts.ready.then(() => {
        if (this._destroyed || !this.xterm) return
        this._refit()
      })
    }

    this._visibilityHandler = () => {
      if (!document.hidden) this.grid.doFitAndResize(true)
    }
    document.addEventListener('visibilitychange', this._visibilityHandler)

    this._themeUnsub = onThemeChange((xtermTheme) => {
      if (this.xterm) this.xterm.options.theme = xtermTheme
    })

    let lastLayout = {
      font_size: text.font_size,
      font_family: text.font_family,
      line_height: text.line_height,
      letter_spacing: text.letter_spacing,
      scrollback: text.scrollback,
    }
    this._textUnsub = onEffectiveTextChange((text) => {
      if (!this.xterm) return
      const layoutChanged =
        text.font_size !== lastLayout.font_size ||
        text.font_family !== lastLayout.font_family ||
        text.line_height !== lastLayout.line_height ||
        text.letter_spacing !== lastLayout.letter_spacing ||
        text.scrollback !== lastLayout.scrollback
      this.xterm.options.fontSize = text.font_size
      this.xterm.options.fontFamily = resolveTerminalFontFamily(
        text.font_family,
        getComputedStyle(document.documentElement).getPropertyValue('--font-mono').trim()
      )
      this.xterm.options.lineHeight = text.line_height
      this.xterm.options.letterSpacing = text.letter_spacing
      this.xterm.options.cursorBlink = text.cursor_blink
      this.xterm.options.cursorStyle = text.cursor_style as any
      this.xterm.options.scrollback = text.scrollback
      if (layoutChanged) {
        lastLayout = {
          font_size: text.font_size,
          font_family: text.font_family,
          line_height: text.line_height,
          letter_spacing: text.letter_spacing,
          scrollback: text.scrollback,
        }
        this._refit()
      }
    })
  }

  focus() {
    if (!this.xterm) return
    this.xterm.focus()
    // Programmatic focus from tab/layout sync is not a user action. Only claim
    // when a trusted local gesture happened recently, or the window itself just
    // gained focus (handled by the window focus listener).
    if (
      typeof document !== 'undefined' &&
      hasRecentTrustedActivity() &&
      document.visibilityState === 'visible' &&
      document.hasFocus() &&
      this._paneVisible()
    ) {
      this.own.markNeeded()
    }
  }

  blur() {
    this.clearVirtualModifiers()
    this.xterm?.blur()
  }

  setVirtualModifiers(modifiers: MobileTerminalModifiers) {
    this.input.setVirtualModifiers(modifiers)
  }

  clearVirtualModifiers(notify = true) {
    this.input.clearVirtualModifiers(notify)
  }

  fit() {
    this._refit()
  }

  adjustFontSize(delta: number) {
    if (!this.xterm) return
    const newSize = Math.max(
      FONT_SIZE_MIN,
      Math.min(FONT_SIZE_MAX, getEffectiveText().font_size + delta)
    )
    setOverride('font_size', newSize)
  }

  resetFontSize() {
    if (!this.xterm) return
    resetOverride('font_size')
  }

  sendData(data: string, force = false) {
    return this.input.sendData(data, force)
  }

  private _resolveSym(data: string, src: 0 | 1, now: number): boolean {
    return this.input.resolveSym(data, src, now)
  }

  private _handleXtermData(rawData: string, fromIme229 = false) {
    this.input.handleXtermData(rawData, fromIme229)
  }

  private _emitInput(data: string): boolean {
    return this.input.emitInput(data)
  }

  getSelection(): string {
    return this.xterm?.getSelection() ?? ''
  }

  get isComposing(): boolean {
    return this._composing
  }

  selectAll() {
    this.xterm?.selectAll()
  }

  pasteText(text: string) {
    if (this.xterm) {
      this.xterm.paste(text)
    } else {
      this._emitInput(text)
    }
  }

  sendInput(data: string) {
    this._emitInput(data)
  }

  destroy() {
    if (this._destroyed) return
    this._destroyed = true
    this.conn.dispose()
    this.tx.clearSnapshotRetry()
    this.tx.reset()
    this.own.dispose()
    this.grid.cancelTimers()
    this._resizeObserver?.disconnect()
    if (this._visibilityHandler) {
      document.removeEventListener('visibilitychange', this._visibilityHandler)
    }
    this._wheel?.cleanup()
    this._wheel = null
    this._touchCleanup?.()
    this._compositionCleanup?.()
    this._imeAnchorDetach?.detach()
    this._imeAnchorDetach = null
    this.ime229.clear()
    this._inputTextarea = null
    this._dropCleanup?.()
    this._dropCleanup = null
    this._overlayCtl?.cleanup()
    this._overlayCtl = null
    this._themeUnsub?.()
    this._textUnsub?.()
    this.pump.reset()
    this.tx.reset()
    if (this.xterm) {
      const xt = this.xterm
      this.xterm = null
      this.fitAddon = null
      try {
        xt.dispose()
      } catch {
        /* already disposed or addon race */
      }
    }
  }

  private _msgDeps: TerminalServerMsgDeps | null = null

  private get msgDeps(): TerminalServerMsgDeps {
    if (!this._msgDeps) {
      this._msgDeps = {
        tx: () => this.tx,
        pump: () => this.pump,
        grid: () => this.grid,
        own: () => this.own,
        xterm: () => this.xterm,
        disconnect: () => this.conn.disconnect(),
        showExit: () => this._overlayCtl?.showExit(),
        showError: (message) => this._overlayCtl?.showError(message),
        onRawOutput: (data) => this.onRawOutput?.(data),
        onShellInfo: (shell) => this.onShellInfo?.(shell),
        onSessionExit: () => this.onSessionExit?.(),
        onDisconnect: () => this.onDisconnect?.(),
        setShellType: (shell) => {
          this._shellType = shell
        },
        setSuppressTitleChange: (value) => {
          this._suppressTitleChange = value
        },
        isSessionExited: () => this._sessionExited,
        setSessionExited: (value) => {
          this._sessionExited = value
        },
      }
    }
    return this._msgDeps
  }

  _refit() {
    this.grid.refit()
  }

  // Thin delegates kept for existing tests and internal call sites.
  private _scheduleSettleResize() {
    this.grid.scheduleSettleResize()
  }

  private _followPeerResize(cols: number, rows: number) {
    this.grid.followPeerResize(cols, rows)
  }

  private _settleRefit() {
    return this.grid.settleRefit()
  }

  private _doFitAndResize(force = false) {
    this.grid.doFitAndResize(force)
  }

  private _applyOwnerGrid() {
    return this.grid.applyOwnerGrid()
  }

  private _fitLocal() {
    return this.grid.fitLocal()
  }

  private _sendResize(cols: number, rows: number): boolean {
    // Only the size owner may resize the PTY. A non-owner's job is to follow
    // the owner's grid; its claim path sends `type: 'claim'` instead.
    if (!this.own.isOwner) return false
    // Suppress during the snapshot window: the server's
    // atomic_resize_and_snapshot does the PTY resize in lockstep with the
    // snapshot encode. A client resize here would race it and re-introduce
    // the refresh-misalign the handshake is meant to fix.
    if (this.tx.snapshotPending) return false
    const resizeMsg: ClientMsg = { type: 'resize', cols, rows }
    if (this.conn.usesTransport && !this.conn.isTransportConnected) return false
    this.conn.send(resizeMsg)
    this.own.setKnownGrid(cols, rows)
    recordThrottled('term.resize.send', { cols, rows }, 250)
    return true
  }

  isMouseModeEnabled(): boolean {
    return isXtermMouseModeEnabled(this.xterm)
  }
}
