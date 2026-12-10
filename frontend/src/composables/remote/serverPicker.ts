import { ref } from 'vue'
import type { FloatWindowContent } from '../../types/floatWindow'
import type { usePluginFloatWindowsStore } from '../../stores/pluginFloatWindows'
import { activeServerId } from './activeServer'

// ─── Server switching: shared surface (Phase B4) ────────────────────────────
//
// `switchServer()` lives in `activeServer.ts`, which must not import the
// settings singleton (`useSettings` → `apiBase` → `activeServer` is a cycle).
// The pieces it needs — the roster lookup, and the UI's view of "which server
// are we on" — therefore live at module scope, where `useAppCore` and the
// components can both reach them. Re-exported from `useAppCore` so existing
// imports keep working.

/**
 * Reactive mirror of the device-level active server id.
 *
 * `activeServer.ts` keeps `activeServerId()` synchronous and non-reactive — 120
 * synchronous `apiUrl()` call sites depend on that — so UI that has to repaint
 * on a switch keeps its own tracked copy. Updated by the switch hooks below.
 */
export const activeServerIdRef = ref(activeServerId())

/** Whether the status-bar server picker is showing.
 *
 *  This is the one switch entry - the status bar's chip is the only UI that
 *  opens it. Mission Control cannot host a second one: its open bit is server
 *  state, so it cannot even open while the active server is unreachable, which
 *  is exactly when a switch is needed. */
export const serverPickerOpen = ref(false)

export function toggleServerPicker(): void {
  serverPickerOpen.value = !serverPickerOpen.value
}

export function closeServerPicker(): void {
  serverPickerOpen.value = false
}

/**
 * Close every open float window, one at a time, through its own close path.
 *
 * Clearing the registry wholesale is *not* equivalent: every window component
 * has to unmount so its own teardown runs, and geometry is persisted globally
 * under `dinotty:floating-win:<id>` — a window left open by the old server
 * would hand its size and position to the *new* server's window with the same
 * id. Clearing the content registry alongside it drops built-in preview
 * windows (files/web), whose entries are not in the store.
 */
export function closeAllFloatWindows(
  store: Pick<ReturnType<typeof usePluginFloatWindowsStore>, 'openIds' | 'close'>,
  contents: Record<string, FloatWindowContent>
): void {
  // Snapshot first: close() mutates openIds, so a live iterator would skip.
  for (const id of [...store.openIds]) store.close(id)
  for (const id of Object.keys(contents)) delete contents[id]
}
