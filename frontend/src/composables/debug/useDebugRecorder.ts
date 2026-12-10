/**
 * Opt-in hang diagnostics for the web shell.
 *
 * Recording is off by default. A freeze is only diagnosable from what was
 * recorded *before* it, so once enabled the recorder keeps a 400-event ring
 * buffer, an "operation in progress" breadcrumb and a throttled localStorage
 * mirror. The mirror is what lets the log survive the browser killing a frozen
 * tab. It is deliberately cheap: no DOM, no console output and no socket
 * listeners unless the default socket wrapper is installed once.
 *
 * Press `Ctrl+Shift+Alt+D` to enable recording and show or hide the panel;
 * touch devices (iPad) use Settings → Diagnostics. `?debug=1` enables it (and
 * opens the panel) on load; `?debug=0` or Stop opts out. The choice persists
 * across reloads. The panel can be hidden without stopping the recording —
 * that is the point: the interesting part happens before the hang, not after
 * it.
 *
 * If the previous page disappeared without a `pagehide` (the renderer was
 * killed while frozen), the recovered log is recorded and kept, but the panel
 * never opens by itself: it only appears when explicitly requested.
 *
 * Imported for its side effects from `main.ts`, before any socket or terminal
 * is created. The implementation is split into `debugRecorderState` (ring
 * buffer and breadcrumbs), `debugRecorderPanel` (HUD), `debugRecorderWebgl`
 * (fault injection) and `debugRecorderLifecycle` (listeners and boot); this
 * module keeps the public surface and the one-time boot.
 */

import { clearEvents, persist, recorderState } from './debugRecorderState'
import { copyEvents, setPanelVisible } from './debugRecorderPanel'
import { boot, showDebugPanel, startRecording, stopRecording } from './debugRecorderLifecycle'

export {
  isWebglDisabled,
  markOp,
  recordEvent,
  recordThrottled,
  setWebglDisabled,
} from './debugRecorderState'
export { dropAllSockets, exhaustWebglContexts, loseAllWebglContexts } from './debugRecorderWebgl'
export {
  showDebugPanel,
  startRecording,
  stopRecording,
  toggleDebugPanel,
} from './debugRecorderLifecycle'

// Small escape hatch for a support session: `dinottyDebug.copy()` in DevTools
// puts the persisted log on the clipboard even if the HUD is hidden.
const debugApi = {
  show: showDebugPanel,
  hide: () => setPanelVisible(false),
  enable: () => startRecording(),
  disable: () => stopRecording(),
  copy: copyEvents,
  clear: () => {
    clearEvents()
    persist()
  },
  dump: () => recorderState.events.slice(),
}

if (typeof window !== 'undefined') {
  ;(window as unknown as { dinottyDebug?: typeof debugApi }).dinottyDebug = debugApi
  if (document.body) boot()
  else window.addEventListener('DOMContentLoaded', boot, { once: true })
}
