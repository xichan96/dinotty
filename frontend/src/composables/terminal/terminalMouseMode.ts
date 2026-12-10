import type { Terminal as XTerm } from '@xterm/xterm'

/**
 * Detects DECSET mouse tracking modes (1000/1002/1003/...) via xterm.js
 * internal API. Tolerates both property and method shapes for
 * areMouseEventsActive across xterm.js versions.
 */
export function isXtermMouseModeEnabled(xterm: XTerm | null): boolean {
  if (!xterm) return false
  try {
    const core = (xterm as any)._core
    const svc = core?.coreMouseService ?? core?.mouseService
    if (svc) {
      const active = svc.areMouseEventsActive
      // xterm 5.5: boolean getter; tolerate older method shape
      return typeof active === 'function' ? (active.call(svc) ?? false) : !!active
    }
    const modes = core?.services?.coreMouseService?._activeProtocol
    if (modes !== undefined) {
      return modes !== 'NONE'
    }
    return false
  } catch {
    return false
  }
}
