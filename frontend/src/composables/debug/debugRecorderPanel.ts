import {
  SESSION,
  clearEvents,
  heapMb,
  isWebglDisabled,
  persist,
  record,
  recorderState,
  setWebglDisabled,
  type DebugEvent,
} from './debugRecorderState'
import { dropAllSockets, loseAllWebglContexts, webglCanvasCount } from './debugRecorderWebgl'

/**
 * The debug HUD (a shadow-DOM overlay). It renders the shared ring buffer and
 * the fault-injection buttons; recording itself continues while it is hidden.
 */

let panelHost: HTMLDivElement | null = null
let renderTimer = 0

function formatTime(t: number): string {
  const d = new Date(t)
  return (
    String(d.getHours()).padStart(2, '0') +
    ':' +
    String(d.getMinutes()).padStart(2, '0') +
    ':' +
    String(d.getSeconds()).padStart(2, '0') +
    '.' +
    String(d.getMilliseconds()).padStart(3, '0')
  )
}

function describe(event: DebugEvent): string {
  const data = event.d ?? {}
  const extra = Object.entries(data)
    .filter(([key]) => key !== 'vis' && key !== 'foc')
    .map(([key, value]) => key + '=' + String(value))
    .join(' ')
  return extra ? extra : ''
}

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

export function copyEvents(): Promise<boolean> {
  const text = JSON.stringify(recorderState.events, null, 1)
  return navigator.clipboard
    ? navigator.clipboard
        .writeText(text)
        .then(() => true)
        .catch(() => false)
    : Promise.resolve(false)
}

function buildPanel(): void {
  if (panelHost) return

  const host = document.createElement('div')
  host.id = 'dinotty-debug-hud'
  const shadow = host.attachShadow({ mode: 'open' })
  // Same shell as the server-log dialog (Settings → Logs → View Log): a dimmed
  // backdrop and a centered card with a header, actions and a scrollable body.
  shadow.innerHTML = `
    <style>
      :host { all: initial; }
      .overlay {
        position: fixed; inset: 0; z-index: 2147483647;
        display: flex; align-items: center; justify-content: center;
        background: rgba(0, 0, 0, 0.6);
      }
      .panel {
        background: var(--bg, #1e1e1e); color: var(--text-secondary, #cccccc);
        border: 1px solid var(--border, #3c3c3c); border-radius: 12px;
        width: 90vw; max-width: 900px; height: 80vh;
        display: flex; flex-direction: column; overflow: hidden;
        font: 12px/1.5 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
        box-shadow: 0 8px 28px rgba(0, 0, 0, 0.45);
      }
      .header {
        display: flex; justify-content: space-between; align-items: center;
        gap: 12px; flex-wrap: wrap;
        padding: 16px 20px; border-bottom: 1px solid var(--border, #3c3c3c);
      }
      .title {
        margin: 0; font-size: 16px; font-weight: 600;
        color: var(--text-primary, #d0d0d0);
      }
      .actions { display: flex; gap: 8px; flex-wrap: wrap; }
      button {
        padding: 6px 10px; border: 1px solid var(--border, #3c3c3c);
        border-radius: 5px; background: var(--bg-input, #2a2a2c);
        color: var(--fg, #cccccc); font: inherit; font-size: 12px;
        white-space: nowrap; cursor: pointer;
      }
      button:hover { background: var(--bg-hover, #333333); }
      button:focus-visible { outline: 1px solid var(--accent, #8a8a8a); }
      .metrics {
        padding: 10px 20px; border-bottom: 1px solid var(--border, #3c3c3c);
        color: var(--text-muted, #858585);
        font-family: inherit; font-size: 11px; word-break: break-word;
      }
      .log { flex: 1; overflow: auto; padding: 16px 20px; margin: 0; white-space: pre; }
      .row { display: flex; gap: 8px; }
      .t { color: var(--text-muted, #858585); flex: none; }
      .prev { color: var(--text-muted, #858585); }
      .ev { color: var(--text-primary, #d0d0d0); }
      .warn { color: var(--warning, #d7a34a); }
      .ws { color: var(--color-blue, #569cd6); }
      .vis { color: var(--color-magenta, #c586c0); }
    </style>
    <div class="overlay" data-role="overlay">
      <div class="panel" role="dialog" aria-label="dinotty debug">
        <div class="header">
          <h3 class="title" title="Ctrl+Shift+Alt+D shows or hides this panel">dinotty debug</h3>
          <div class="actions">
            <button data-act="killgl">Kill GL</button>
            <button data-act="dropws">Drop WS</button>
            <button data-act="togglewgl"></button>
            <button data-act="copy">Copy</button>
            <button data-act="clear">Clear</button>
            <button data-act="stop">Stop</button>
            <button data-act="hide">Close</button>
          </div>
        </div>
        <div class="metrics"></div>
        <div class="log"></div>
      </div>
    </div>
  `
  const metrics = shadow.querySelector('.metrics') as HTMLDivElement
  const log = shadow.querySelector('.log') as HTMLDivElement
  const toggleButton = shadow.querySelector('[data-act="togglewgl"]') as HTMLButtonElement
  const copyButton = shadow.querySelector('[data-act="copy"]') as HTMLButtonElement

  const render = (): void => {
    if (!recorderState.recording || !recorderState.panelVisible) return
    const lastMessageAge =
      recorderState.lastMessageAt > 0
        ? ((Date.now() - recorderState.lastMessageAt) / 1000).toFixed(1) + 's ago'
        : 'never'
    metrics.textContent =
      'vis=' +
      document.visibilityState +
      ' focus=' +
      document.hasFocus() +
      ' lag=' +
      String(recorderState.lastHeartbeatLag) +
      'ms heap=' +
      (heapMb() ?? '-') +
      'MB ws=' +
      recorderState.sockets.size +
      ' msgs=' +
      recorderState.totalMessages +
      ' last=' +
      lastMessageAge +
      ' gl=' +
      webglCanvasCount() +
      ' xterm=' +
      document.querySelectorAll('.xterm').length +
      ' op=' +
      (recorderState.lastOp?.n ?? '-') +
      (recorderState.recoveredFromCrash
        ? ' PREV=abnormal(' + recorderState.recoveredLastEvent + ')'
        : '')
    toggleButton.textContent = isWebglDisabled() ? 'WebGL: off' : 'WebGL: on'

    const rows: string[] = []
    const recent = recorderState.events.slice(-40).reverse()
    for (const event of recent) {
      const sessionMark = event.s === SESSION ? ' ' : '·'
      const css =
        event.e === 'longtask' || event.e === 'ws-close' || event.e === 'ws-error'
          ? 'warn'
          : event.e.startsWith('ws-')
            ? 'ws'
            : event.e === 'vis' || event.e === 'focus' || event.e === 'blur'
              ? 'vis'
              : 'ev'
      rows.push(
        '<div class="row' +
          (event.s === SESSION ? '' : ' prev') +
          '"><span class="t">' +
          sessionMark +
          formatTime(event.t) +
          '</span><span class="' +
          css +
          '">' +
          escapeHtml(event.e) +
          ' ' +
          escapeHtml(describe(event)) +
          '</span></div>'
      )
    }
    log.innerHTML = rows.join('')
  }

  shadow.addEventListener('click', (event) => {
    const targetEl = event.target as HTMLElement
    const target = targetEl.closest('button') as HTMLButtonElement | null
    if (!target) {
      // Clicking the dimmed backdrop closes the dialog, like the log viewer.
      if (targetEl.dataset.role === 'overlay') setPanelVisible(false)
      return
    }
    const act = target.dataset.act
    if (act === 'killgl') {
      loseAllWebglContexts()
    } else if (act === 'dropws') {
      dropAllSockets()
    } else if (act === 'togglewgl') {
      setWebglDisabled(!isWebglDisabled())
      window.location.reload()
    } else if (act === 'clear') {
      clearEvents()
      persist()
      record('cleared')
    } else if (act === 'copy') {
      void copyEvents().then((ok) => {
        copyButton.textContent = ok ? 'Copied' : 'Copy failed'
        window.setTimeout(() => {
          copyButton.textContent = 'Copy'
        }, 1500)
      })
    } else if (act === 'hide') {
      setPanelVisible(false)
    } else if (act === 'stop') {
      recorderState.stopHandler?.()
    }
    render()
  })

  document.body.appendChild(host)
  panelHost = host
  recorderState.panelRender = render
  renderTimer = window.setInterval(render, 500)
  render()
}

export function setPanelVisible(visible: boolean): void {
  if (visible === recorderState.panelVisible) return
  recorderState.panelVisible = visible
  if (visible) {
    buildPanel()
  } else {
    if (renderTimer) {
      window.clearInterval(renderTimer)
      renderTimer = 0
    }
    panelHost?.remove()
    panelHost = null
    recorderState.panelRender = null
  }
}
