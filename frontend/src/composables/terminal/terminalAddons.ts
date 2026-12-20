// xterm addons and OSC 52 clipboard writes, extracted from useTerminal.attach.
import type { Terminal as XTerm } from '@xterm/xterm'
import { Unicode11Addon } from '@xterm/addon-unicode11'
import { WebglAddon } from '@xterm/addon-webgl'
import { SearchAddon } from '@xterm/addon-search'
import { ImageAddon } from '@xterm/addon-image'
import { isWebglDisabled, recordEvent } from '../debug/useDebugRecorder'
import { copyToClipboard } from '../../utils/clipboard'

/** OSC 52: clipboard write, enabling copy from inside tmux/zellij/Claude. */
export function registerOsc52Clipboard(xterm: XTerm) {
  xterm.parser.registerOscHandler(52, (data: string) => {
    const sep = data.indexOf(';')
    if (sep === -1) return true
    const payload = data.slice(sep + 1)
    if (payload === '?') return true // read request — not supported
    try {
      const bytes = Uint8Array.from(atob(payload), (c) => c.charCodeAt(0))
      const text = new TextDecoder('utf-8').decode(bytes)
      if (text) void copyToClipboard(text).catch(() => {})
    } catch {
      /* ignore malformed payload */
    }
    return true
  })
}

/** Load Unicode11, WebGL (when enabled) and search addons. */
export function installTerminalAddons(xterm: XTerm): { searchAddon: SearchAddon } {
  const unicode11 = new Unicode11Addon()
  xterm.loadAddon(unicode11)
  xterm.unicode.activeVersion = '11'

  if (!isWebglDisabled()) {
    try {
      const webgl = new WebglAddon()
      webgl.onContextLoss(() => {
        recordEvent('gl-lost')
        webgl.dispose()
        // Disposing restores the canvas renderer but doesn't redraw; without
        // refresh the terminal looks frozen until the next resize.
        const rows = xterm.rows || 1
        xterm.refresh(0, Math.max(0, rows - 1))
      })
      xterm.loadAddon(webgl)
      recordEvent('gl-ok')
    } catch {
      /* DOM renderer fallback */
      recordEvent('gl-fail')
    }
  }

  // Inline images via iTerm2 IIP (OSC 1337). Advertised to child processes as
  // DINOTTY_IMAGE_PROTOCOL=iterm2 and LC_TERMINAL=iTerm2. Loaded after WebGL
  // so its overlay canvas sits above the active renderer; sixel stays off to
  // limit parser surface. Size reports (CSI 14/16/18 t) stay on so programs
  // can query pixel/cell metrics when laying out images.
  const imageAddon = new ImageAddon({
    iipSupport: true,
    sixelSupport: false,
    enableSizeReports: true,
  })
  xterm.loadAddon(imageAddon)

  const searchAddon = new SearchAddon()
  xterm.loadAddon(searchAddon)
  return { searchAddon }
}
