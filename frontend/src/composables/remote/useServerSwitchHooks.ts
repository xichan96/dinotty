// Server-switch hook registration (teardown steps 2-6, bring-up 8-9).
// The hooks themselves stay here; ordering is the design-doc order, because
// activeServer.ts runs them in registration order.
import type { Ref } from 'vue'
import type { Tab } from '../../types/pane'
import type { FloatWindowContent } from '../../types/floatWindow'
import type { usePluginFloatWindowsStore } from '../../stores/pluginFloatWindows'
import { markCookieAuthenticated } from '../shared/apiBase'
import { markServerVerified, useRemoteServers } from './useRemoteServers'
import { ensureCapabilities } from './serverCapabilities'
import { sendMcOp, useMissionControlState } from '../layout/useMissionControlState'
import {
  activeServerId,
  registerServerTargetResolver,
  registerSwitchReconnect,
  registerSwitchTeardown,
} from './activeServer'

export interface ServerSwitchDeps {
  persistNow: () => void
  session: { setTabs: (tabs: Tab[]) => void }
  activePaneId: Ref<string | null>
  nextTick: () => Promise<void>
  syncWs: { closeWs: () => void; connectSyncWS: () => void; isConnected: () => boolean }
  floatWindows: ReturnType<typeof usePluginFloatWindowsStore>
  previewFloatContents: Record<string, FloatWindowContent>
  closeAllFloatWindows: (
    floatWindows: ReturnType<typeof usePluginFloatWindowsStore>,
    contents: Record<string, FloatWindowContent>
  ) => void
  loadedPlugins: Map<string, unknown>
  unloadPlugin: (id: string) => Promise<void>
  monitorData: Ref<unknown>
  cpuHistory: Ref<number[]>
  memHistory: Ref<number[]>
  netRxHistory: Ref<number[]>
  netTxHistory: Ref<number[]>
  gpuUtilHistory: Ref<number[][]>
  gpuMemHistory: Ref<number[][]>
  notif: { notifications: Ref<unknown[]> }
  activeServerIdRef: Ref<string>
  closeServerPicker: () => void
  settingsStore: { load: () => Promise<void> }
  loadAll: () => void | Promise<void>
  toast?: { success: (message: string) => void; warning: (message: string) => void }
}

export function useServerSwitchHooks(deps: ServerSwitchDeps) {
  const {
    persistNow,
    session,
    activePaneId,
    nextTick,
    syncWs,
    floatWindows,
    previewFloatContents,
    closeAllFloatWindows,
    loadedPlugins,
    unloadPlugin,
    monitorData,
    cpuHistory,
    memHistory,
    netRxHistory,
    netTxHistory,
    gpuUtilHistory,
    gpuMemHistory,
    notif,
    activeServerIdRef,
    closeServerPicker,
    settingsStore,
    loadAll,
    toast,
  } = deps

  // ─── Server switching (Phase B4) ───────────────────────────────────
  //
  // `switchServer()` itself lives in `activeServer.ts`, which must stay free of
  // the `apiBase` import cycle, so the subsystems it has to tear down and bring
  // back up register themselves here. Hooks run in registration order, so the
  // order of the calls below *is* the teardown order from "切换时的 teardown
  // 顺序" in the design doc (steps 2-6) followed by the bring-up order (8-9).
  // Step 1 (the reachability probe) and step 7 (persisting the id) belong to
  // `switchServer` itself, which brackets the two hook runs.

  /** Mission Control's open bit at the moment of the switch. The mirror is
   *  reset in step 6, so step 9 needs it captured beforehand. */
  let mcOpenBeforeSwitch = false

  /** Resolves a roster id for the pre-switch probe. It returns the id alone:
   *  the hub looks the entry up itself, because the token never reaches the
   *  client. Only `name`/`url` ride along, and only for error messages.
   *
   *  Reads the *hub's* roster (`useRemoteServers`), not the active server's
   *  settings payload. The two differ the moment we are on a remote server,
   *  and they differ again the moment the manager saves: a PUT updates the
   *  hub's roster immediately but leaves this client's `settings` copy stale,
   *  so resolving against it would refuse to switch to a server the user had
   *  just added. `relayPrefix()` builds `/__srv/<id>` and the *hub* resolves
   *  that id, which makes the hub's roster the only authority on whether it
   *  exists. */
  registerServerTargetResolver((id) => {
    const srv = useRemoteServers().servers.value.find((s) => s.id === id)
    return srv && !srv.local ? { id: srv.id, name: srv.name, url: srv.url } : null
  })

  // ── Steps 2-6: teardown, all of it still under the *old* server id ──

  // Step 2 - flush the old server's tabs to disk. Must happen before the id
  // moves, or the write lands in the new server's namespace
  // (`scopedKey('dinotty_tabs')` reads the active id).
  registerSwitchTeardown(() => {
    persistNow()
  })

  // Step 3 - drop the session's panes. Their unmount runs
  // `transport.disconnect()` for every TerminalPane; awaiting the tick means
  // the old panes are gone before the new server's arrive.
  registerSwitchTeardown(async () => {
    session.setTabs([])
    activePaneId.value = null
    await nextTick()
  })

  // Step 4 - drop the sync socket. It must not auto-reconnect: the old socket
  // belongs to the old server, and a reconnect racing step 9 would re-open it
  // against the wrong server (or leak a second one).
  registerSwitchTeardown(() => {
    syncWs.closeWs()
  })

  // Step 5 - float windows and the per-server state that outlives the
  // component tree.
  registerSwitchTeardown(async () => {
    closeAllFloatWindows(floatWindows, previewFloatContents)
    // Let the host unmount each window so its own teardown runs before the new
    // server mounts anything.
    await nextTick()
    // Unload every plugin module: they were activated against the old server,
    // and a full unload is what removes their injected CSS and closes the
    // workspace-watch sockets they opened. Without `stopUiProcesses` this is
    // local-only — we leave the old server silently, never sending it a
    // shutdown it did not ask for. `loadAll()` in step 8 re-populates the
    // registry from the new server.
    for (const id of [...loadedPlugins.keys()]) await unloadPlugin(id)
    // Monitor samples, histories and notifications all describe the old
    // server. Clearing the list re-persists the session history as empty.
    monitorData.value = null
    cpuHistory.value = []
    memHistory.value = []
    netRxHistory.value = []
    netTxHistory.value = []
    gpuUtilHistory.value = []
    gpuMemHistory.value = []
    notif.notifications.value = []
  })

  // Step 6 - reset the Mission Control mirror. It is a module-level singleton,
  // so without this the new server would open showing the old server's
  // selection.
  registerSwitchTeardown(() => {
    const mc = useMissionControlState()
    mcOpenBeforeSwitch = mc.open
    mc.open = false
    mc.selectedWorkspaceId = null
    mc.selectedTabId = null
    mc.selectedTabTitle = null
    // The mirror is now a leftover, not a reading: `synced` is what the
    // older-server downgrade consults before turning a `set` into a `toggle`,
    // and a `toggle` sent on a guess would close another device's overview.
    // The new server's `mc_snapshot` sets it again.
    mc.synced = false
  })

  // ── Steps 8-9: bring-up against the new server ──

  registerSwitchReconnect(async () => {
    // The UI mirror is updated here rather than in `switchServer` so a failing
    // bring-up cannot leave it claiming a server we never reached.
    activeServerIdRef.value = activeServerId()
    closeServerPicker()
    // Everything below is addressed to the hub, and the hub is where this
    // session is actually authenticated (loopback bypass in the desktop app,
    // the hub cookie in the browser). Without this the new id has no session
    // flag, `hasAuthToken()` is false, and `loadSettings()` below early-returns
    // — leaving the old server's settings in place for the next PUT to write
    // to the new server.
    markCookieAuthenticated()
    // Which calls the new server understands. Asked here rather than on first
    // use so a click never waits on it, and re-asked on every switch because
    // the map is keyed by server id - the answer that matters is this one's.
    void ensureCapabilities()
    // Step 8 - `settings` is a global singleton ref, so it still holds the old
    // server's values.
    await settingsStore.load()
    // The switched-to server is in the roster by definition: `switchServer`
    // refuses an id the resolver cannot find, and the probe passed with the
    // token we hold. Recording it keeps the switchers' lock icon honest now
    // that it is no longer inferred from a relayed settings payload.
    markServerVerified(activeServerId())
    void loadAll()
  })

  registerSwitchReconnect(async () => {
    // Step 9 - reconnect, then restore Mission Control on the new server.
    syncWs.connectSyncWS()
    if (!mcOpenBeforeSwitch) return
    mcOpenBeforeSwitch = false
    // `sendSync` silently drops the op while the socket is CONNECTING, so the
    // Set has to wait for the channel. The `syncConnected` *flag* is not enough
    // to test: step 4 closed the old socket, and its `onclose` may not have
    // flipped the flag back yet, so it can still read `true` here while the
    // only socket is the new, unopened one. `isConnected()` asks the socket.
    if (!(await waitForSyncOpen())) {
      console.warn('[activeServer] sync socket did not come up; Mission Control stays closed')
      return
    }
    sendMcOp({ kind: 'set', open: true })
  })

  /** Resolve `true` once the sync socket is OPEN, or `false` after ~5s. */
  async function waitForSyncOpen(attempts = 25, intervalMs = 200): Promise<boolean> {
    for (let i = 0; i < attempts; i++) {
      if (syncWs.isConnected()) return true
      await new Promise((resolve) => setTimeout(resolve, intervalMs))
    }
    return syncWs.isConnected()
  }
}
