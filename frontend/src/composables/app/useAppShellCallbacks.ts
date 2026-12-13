// Small app-shell callbacks: reload, login success, settings/token hooks and
// the shell-error toast with its "open settings" action.
import { h, type Ref } from 'vue'
import { getApiBase, markCookieAuthenticated } from '../shared/apiBase'
import { reconcileActiveServer } from '../remote/useRemoteServers'
import { initMonitorHistory } from '../system/useMonitor'
import type { useDetachedWindowsStore } from '../../stores/detachedWindowsStore'
import type { useSettingsStore } from '../../stores/settingsStore'
import { canFixShellErrorInSettings, shellErrorMessage } from '../../utils/shellError'

export interface AppShellCallbacksDeps {
  ui: { setAuthenticated: (value: boolean) => void }
  settingsOpen: Ref<boolean>
  detachedStore: ReturnType<typeof useDetachedWindowsStore>
  settingsStore: ReturnType<typeof useSettingsStore>
  loadAll: () => void | Promise<void>
  syncWs: { closeWs: () => void; connectSyncWS: () => void }
  toast: {
    error: (message: unknown, options?: { timeout?: number }) => void
  }
  t: (key: string) => string
}

export function useAppShellCallbacks(deps: AppShellCallbacksDeps) {
  function reloadApp() {
    window.location.reload()
  }

  async function onLoginSuccess() {
    markCookieAuthenticated()
    deps.ui.setAuthenticated(true)
    await getApiBase()
    // The Rust process still owns windows from before a reload; rebuild the
    // filter before tabs mount their panes.
    await deps.detachedStore.refreshFromRust()
    // Drop a stale active-server id before settings/tabs/sync read it.
    await reconcileActiveServer()
    await deps.settingsStore.load()
    void deps.loadAll()
    void deps.syncWs.connectSyncWS()
    initMonitorHistory()
  }

  function onOpenSettingsRequest() {
    deps.settingsOpen.value = true
  }

  function onTokenChanged() {
    deps.syncWs.closeWs()
    deps.syncWs.connectSyncWS()
  }

  function showShellApiError(error: unknown, fallbackKey: string) {
    const message = shellErrorMessage(error, deps.t, fallbackKey)
    if (!canFixShellErrorInSettings(error)) {
      deps.toast.error(message)
      return
    }
    deps.toast.error(
      h('div', { class: 'notif-toast-content' }, [
        h('span', { class: 'notif-toast-body' }, message),
        h(
          'button',
          {
            class: 'notif-toast-btn',
            onClick: () => {
              deps.settingsOpen.value = true
            },
          },
          deps.t('settings.title')
        ),
      ]),
      { timeout: 8000 }
    )
  }

  return { reloadApp, onLoginSuccess, onOpenSettingsRequest, onTokenChanged, showShellApiError }
}
