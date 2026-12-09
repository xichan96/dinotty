import {
  ref,
  shallowReactive,
  shallowRef,
  computed,
  watch,
  provide,
  nextTick,
  h,
  type ComponentPublicInstance,
  type Ref,
} from 'vue'
import { randomId } from '../utils/id'
import TabBar from '../components/terminal/TabBar.vue'
import type { TabInfo } from '../components/terminal/TabBar.vue'
import TerminalPane from '../components/terminal/TerminalPane.vue'
import type { Tab, TerminalTab, LeafPane, PaneLayout, DropPosition } from '../types/pane'
import { getAllLeaves, findLeaf, findFirstLeaf, ensureSplitRoot, paneKind } from '../types/pane'
import { createFrozenSendFn, type SendDataFn } from '../utils/frozenSend'
import { setTauriWindowTitle, updateDocumentTitle } from '../utils/windowTitle'
import { getApiBase, markCookieAuthenticated } from './apiBase'
import { isTauri, tauriInvoke } from './useTransport'
import { isTouchDevice, setKbTypingLock } from './useTerminal'
import { useI18n } from './useI18n'
import { hasOpenGuard } from '../utils/keyboardGuardMode'
import {
  isImeDiagnosticsEnabled,
  setImeDiagnosticsEnabled,
  syncImeDiagnosticsFromLocation,
} from '../utils/imeDiagnostics'
import { FOCUS_ACTIVE_KEY } from './useFocusActive'
import { useSshAuth } from './useSshAuth'
import type { SshConnectResult } from './useSshConnectFlow'
import { useCursorPicker } from './useCursorPicker'
import { useOverviewCallbacks } from './useOverviewCallbacks'
import { markServerVerified, reconcileActiveServer, useRemoteServers } from './useRemoteServers'
import { useNotificationPresentation } from './useNotificationPresentation'
import {
  setToastInstance,
  setActiveReadContext,
  evaluateActiveRead,
  aggregateSeverity,
} from './useNotification'
import { getIsAppForeground, onAppForegroundGain } from './useAppForeground'
import { usePluginLoader, handlePluginChanged } from './usePluginLoader'
import { usePluginLauncher } from './usePluginLauncher'
import { usePluginFloatWindowsStore } from '../stores/pluginFloatWindows'
import type { FloatWindowContent, PreviewOpenMode } from '../types/floatWindow'
import { floatWindowId, resolvePreviewOpenMode } from '../types/floatWindow'
import { settings } from './useSettings'
import { useTabLifecycle } from './useTabLifecycle'
import { useDetachedWindows } from './useDetachedWindows'
import { usePreviewLauncher } from './usePreviewLauncher'
import { useServerSwitchHooks } from './useServerSwitchHooks'
import { useKeyboardHostState } from './useKeyboardHostState'
import { useTemplateDialogs } from './useTemplateDialogs'
import { usePaneCloseActions } from './usePaneCloseActions'
import { usePluginActivePane } from './usePluginActivePane'
import { useTerminalSendFocus } from './useTerminalSendFocus'
import { useAppShellCallbacks } from './useAppShellCallbacks'
import type { PreviewOpenPayload } from './usePreviewLauncher'
import { tabKey } from '../utils/tabKey'
import type { PreviewDockRequest } from './previewWindowBridge'
import { setMcSender, sendMcOp, useMissionControlState } from './useMissionControlState'
import { ensureCapabilities } from './serverCapabilities'
import { useSplitPane } from './useSplitPane'
import { setPendingFileReveal } from './pendingFileReveal'
import { useSyncWebSocket, setPluginChangedHandler } from './useSyncWebSocket'
import type { SyncClientMsg } from '../types/protocol'
import { workspaceIdFromPaneId } from '../utils/pluginPaneId'
import {
  buildNotificationPaneLabels,
  buildTabIndicators,
  visibleTabs,
  workspaceIdOfTab as workspaceIdOfTabPure,
} from '../utils/appTabPresentation'
import {
  initMonitorHistory,
  monitorData,
  cpuHistory,
  memHistory,
  netRxHistory,
  netTxHistory,
  gpuUtilHistory,
  gpuMemHistory,
} from './useMonitor'
import {
  activeServerId,
  registerServerTargetResolver,
  registerSwitchReconnect,
  registerSwitchTeardown,
} from './activeServer'
import { refreshPluginPreview } from './useTabPreview'
import { useIsMobile } from './useIsMobile'
import { useWorkspaces, DEFAULT_WORKSPACE_ID, toActiveWorkspaceId } from './useWorkspaces'
import { shellEscapePath } from '../utils/shell'
import { buildRunCodeCommand } from '../utils/runCodeCommand'
import { resolveAbbr, resolveColor } from '../utils/workspaceIcon'
import { canFixShellErrorInSettings, shellErrorMessage } from '../utils/shellError'
import {
  initHostKeyboardProviders,
  SYSTEM_KEYBOARD_ID,
  useKeyboardProviders,
} from './useKeyboardProviders'
import type { MobileInputMode } from './useSettings'
import { useSessionStore } from '../stores/sessionStore'
import { useUiStore } from '../stores/uiStore'
import { useSettingsStore } from '../stores/settingsStore'
import { useDetachedWindowsStore } from '../stores/detachedWindowsStore'
import { useDesktopLifecycle } from './useDesktopLifecycle'
import { useNotification } from './useNotification'
import { useToast } from 'vue-toastification'
import { storeToRefs } from 'pinia'

// ─── Server switching: shared surface (Phase B4) ────────────────────────────
//
// `switchServer()` lives in `activeServer.ts`, which must not import the
// settings singleton (`useSettings` → `apiBase` → `activeServer` is a cycle).
// The pieces it needs — the roster lookup, and the UI's view of "which server
// are we on" — therefore live here, at module scope, where both `useAppCore`
// and the components can reach them.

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

export interface AppCoreOptions {
  session: ReturnType<typeof useSessionStore>
  ui: ReturnType<typeof useUiStore>
  settingsStore: ReturnType<typeof useSettingsStore>
  persist: () => void
  persistNow: () => void
  disposePersist: () => void
  desktopLifecycle: ReturnType<typeof useDesktopLifecycle>
  toast: ReturnType<typeof useToast>
  notif: ReturnType<typeof useNotification>
  tabBarRef: Ref<InstanceType<typeof TabBar> | null>
}

export function useAppCore(options: AppCoreOptions) {
  const {
    session,
    ui,
    settingsStore,
    persist,
    persistNow,
    disposePersist,
    desktopLifecycle,
    toast,
    notif,
    tabBarRef,
  } = options
  const { tabs, activePaneId, tabList, activeTabType, activeTab, isBroadcastActive, canBroadcast } =
    storeToRefs(session)
  const { kbVisible, settingsOpen, authenticated, authProbe, needsSetup } = storeToRefs(ui)
  const detachedStore = useDetachedWindowsStore()
  const appSettings = settingsStore.settings
  const { t, locale } = useI18n()
  const presentationSettings = useNotificationPresentation().settings
  const isMobile = useIsMobile().isMobile

  const {
    kbTyping,
    terminalImeFocused,
    mobileInputGuideVisible,
    systemActionKeyboardOpen,
    kbDebugEnabled,
    syncKbDebugFlag,
    imeDebugEnabled,
    syncImeDebugFlag,
    toggleImeDebug,
    keyboardProviders,
    resolveActiveKeyboardProvider,
    effectiveMobileInputMode,
    activeTerminalLeaf,
    hasActiveTerminalLeaf,
    activeTerminalSourcePane,
    activeKeyboardProvider,
    keyboardProviderComponent,
    persistentSystemToolbar,
    systemToolbarVisible,
    keyboardHostRef,
    systemToolbarRef,
    termRefs,
    filesRefs,
    webRefs,
    onSshConnectRef,
  } = useKeyboardHostState({ appSettings, activeTab, kbVisible, isMobile })

  let sendSyncFn: (msg: SyncClientMsg) => void = () => {}

  const clearToastInstance = setToastInstance(toast)
  const clearActiveReadContext = setActiveReadContext({
    getActiveFocusedPaneId: () =>
      activeTab.value?.type === 'terminal' ? activeTab.value.activePaneId : null,
    isAppForeground: getIsAppForeground,
    getActiveTabPaneIds: () => {
      const tab = activeTab.value
      if (!tab) return []
      return tab.type === 'terminal'
        ? [tab.paneId, ...getAllLeaves(tab.layout).map((leaf) => leaf.paneId)]
        : [tab.paneId]
    },
  })
  const stopForegroundGainSubscription = onAppForegroundGain(evaluateActiveRead)
  const cursorPicker = useCursorPicker({ tabs, activePaneId, toast, t })
  const { loadedPlugins, loadAll, unloadPlugin, getPluginContext, pluginList, allCommands } =
    usePluginLoader()

  // ── Workspace filtering ──────────────────────────────────────────
  const {
    workspaces,
    activeWorkspaceId,
    activeWorkspace,
    activeWorkspacePath,
    activeWorkspaceName,
    matchWorkspace,
    activateWorkspace,
    cancelPendingWorkspaceActivation,
  } = useWorkspaces()

  const activeWorkspaceAbbr = computed(() =>
    activeWorkspace.value ? resolveAbbr(activeWorkspace.value) : ''
  )
  const activeWorkspaceColor = computed(() =>
    activeWorkspace.value ? resolveColor(activeWorkspace.value) : undefined
  )

  const visibleTabList = computed(() =>
    visibleTabs(tabList.value, tabs.value, {
      isDetached: detachedStore.isDetached,
      matchWorkspace,
      activeWorkspaceId: activeWorkspaceId.value,
    })
  )

  /** Tabs the main window actually mounts. App.vue renders this instead of the
   *  full store list so a detached tab's TerminalPane unmounts (no double
   *  attach); the tab itself stays in the store for Mission Control. */
  const contentTabs = computed(() => detachedStore.withoutDetached(tabs.value))

  /** Aggregated per-tab unread notification severity (rolls up all leaves of a split tab). */
  const tabIndicators = computed(() =>
    buildTabIndicators(tabs.value, !!presentationSettings.channels.tab_indicator, aggregateSeverity)
  )

  /** Enriched pane labels with workspace and tab context for notifications */
  const notificationPaneLabels = computed(() =>
    buildNotificationPaneLabels(tabs.value, workspaces.value, matchWorkspace)
  )

  // ── Tab / split orchestration ────────────────────────────────────
  const {
    newTab,
    applyTemplate,
    resolveTab,
    resolveTabWorkspace,
    clearResolvedTabNotifications,
    commitLocalActivePane,
    scrollActiveTabIntoView,
    activateTab,
    revealPane,
    reorderTab,
    onRenameTab,
    requestCloseTab,
    closeTab,
    focusActive,
  } = useTabLifecycle({
    tabs,
    activePaneId,
    session,
    ui,
    appSettings,
    activeWorkspaceId,
    workspaces,
    matchWorkspace,
    activateWorkspace,
    cancelPendingWorkspaceActivation,
    workspaceIdOfTab: (tab: Tab) => workspaceIdOfTabPure(tab, matchWorkspace),
    activeWorkspacePath,
    notif,
    termRefs,
    webRefs,
    filesRefs,
    isMobile,
    tabBarRef,
    persist,
    persistNow,
    onSshConnectRef,
    sendSync: (msg) => sendSyncFn(msg),
    showCreateTerminalError: (error) => showShellApiError(error, 'terminal.createFailed'),
  })

  // Detaching a tab is a local display move: it never calls `apiActivatePane`,
  // so other clients keep their own focus (design "Active tab / active workspace").
  const detachedWindows = useDetachedWindows({
    tabs,
    activePaneId,
    activeWorkspaceId,
    workspaceIdOfTab: (tab: Tab) => workspaceIdOfTabPure(tab, matchWorkspace),
    visibleTabList,
    commitLocalActivePane,
    focusActive,
    closeTab,
    toast,
    t,
  })

  // Overlay host is a sibling of #app-root and cannot reach this per-instance
  // composable state directly, so focusActive is provided for it (design R4).
  provide(FOCUS_ACTIVE_KEY, focusActive)

  const {
    overviewOpen,
    openOverview,
    closeOverview,
    onOverviewActivate,
    onOverviewCloseTab,
    onOverviewCloseTerminal,
    onCloseTabsBulk,
    onOverviewNewTab,
    onOverviewNewTabSsh,
    onOverviewRenameTab,
  } = useOverviewCallbacks({
    tabs,
    activePaneId,
    activeWorkspaceId,
    termRefs,
    session,
    activateTab,
    activateWorkspace,
    closeTab,
    requestCloseTab,
    newTab,
    persist,
    commitLocalActivePane,
    focusActive,
    sendSync: (msg) => sendSyncFn(msg),
    toast,
  })
  const currentTabIndex = computed(
    () => visibleTabList.value.findIndex((t) => t.paneId === activePaneId.value) + 1
  )
  const currentTabTitle = computed(() => {
    const tab = tabs.value.find((t) => t.paneId === activePaneId.value)
    if (!tab) return ''
    if (tab.type === 'terminal')
      return tab.customTitle ?? findLeaf(tab.layout, tab.activePaneId)?.title ?? 'Terminal'
    return tab.title
  })

  // Capture plugin preview when active tab changes to a plugin tab (handles initial load)
  // and remember the last terminal cwd so plugins can derive a default working directory
  // even when a non-terminal tab (e.g. a plugin tab) is currently active.
  const lastTerminalCwd = ref<string | null>(null)
  watch(activePaneId, (paneId) => {
    const tab = tabs.value.find((t) => t.paneId === paneId)
    if (!tab) return
    if (tab.type === 'terminal') {
      if (tab.cwd) lastTerminalCwd.value = tab.cwd
      const pluginLeaf = getAllLeaves(tab.layout).find((l) => l.kind === 'plugin')
      if (pluginLeaf) nextTick(() => refreshPluginPreview(pluginLeaf.paneId))
    } else if (tab.type === 'plugin') {
      nextTick(() => refreshPluginPreview(tab.paneId))
    }
  })

  watch(
    locale,
    (l) => {
      // The resolved tag itself is already a valid BCP-47 tag (`en-US`,
      // `zh-CN`, an installed pack's tag), so no locale-specific mapping.
      document.documentElement.lang = l
    },
    { immediate: true }
  )
  watch(
    () => activeWorkspaceName.value,
    (wsName) => {
      const title = updateDocumentTitle(wsName)
      if (isTauri()) {
        void setTauriWindowTitle(title, tauriInvoke, () =>
          (window as any).__TAURI__?.window?.getCurrentWindow?.()
        )
      }
    },
    { immediate: true }
  )

  const outputListeners = new Set<(paneId: string, data: string) => void>()

  const syncWs = useSyncWebSocket({
    termRefs,
    persist,
    focusActive,
    newTab: async () => {
      await newTab()
    },
  })

  const { reloadApp, onLoginSuccess, onOpenSettingsRequest, onTokenChanged, showShellApiError } =
    useAppShellCallbacks({
      ui,
      settingsOpen,
      detachedStore,
      settingsStore,
      loadAll,
      syncWs,
      toast,
      t,
    })
  sendSyncFn = syncWs.sendSync
  // Wire MC ops from overview components to the sync WS. Components call
  // `sendMcOp` (from useMissionControlState) which routes through this sender.
  setMcSender((op) => sendSyncFn({ type: 'mission_control_op', op }))
  // Late-bind the plugin_changed handler: a static import from usePluginLoader
  // inside useSyncWebSocket would create a circular module-init (plugin loader →
  // event bridge → useSyncWebSocket) that TDZ-crashes at startup. Bound here so
  // it is ready before any WS plugin_changed message can arrive.
  setPluginChangedHandler(handlePluginChanged)

  const sshAuth = useSshAuth({ syncWs })
  const { sshAuthVisible, sshAuthHost, sshAuthPrompts } = sshAuth

  // Set up SSH keyboard-interactive auth handler
  syncWs.setSshAuthPromptHandler(
    (paneId: string, prompts: Array<{ prompt: string; echo: boolean }>) => {
      // Find the host info from tabs
      const tab = tabs.value.find((t) => {
        if (t.type !== 'terminal') return false
        return t.paneId === paneId || !!findLeaf(t.layout, paneId)
      })
      let host = paneId
      if (tab && tab.type === 'terminal') {
        const leaf = findLeaf(tab.layout, paneId)
        host = leaf?.title || paneId
      }
      sshAuth.showPrompt(paneId, prompts, host)
    }
  )

  const splitPane = useSplitPane({
    tabs,
    activePaneId,
    termRefs,
    webRefs,
    filesRefs,
    genPaneId: randomId,
    sendSync: (msg) => sendSyncFn(msg),
    sendLayoutSync: syncWs.sendLayoutSync,
    persist,
    showSplitTerminalError: (error) => showShellApiError(error, 'terminal.splitFailed'),
  })

  /** Stable key for tab v-for — uses the first leaf paneId which never changes */

  function onDividerDragEnd(tab: Tab) {
    if (tab.type === 'terminal') {
      persist()
      syncWs.sendLayoutSync(tab.paneId, tab.layout, tab.activePaneId)
    }
  }

  function onDropOnTab(srcTabId: string, srcPaneId: string, dstTabId: string, pos: DropPosition) {
    // Find the active pane in dst tab as the drop target
    const dstTab = tabs.value.find((t) => t.paneId === dstTabId)
    if (!dstTab || dstTab.type !== 'terminal') return
    const direction = pos === 'left' || pos === 'right' ? 'left' : ('right' as const)
    void splitPane.movePaneToTab(srcTabId, srcPaneId, dstTabId, dstTab.activePaneId, direction)
  }

  function onDropExtract(srcTabId: string, srcPaneId: string, _targetIndex: number) {
    void splitPane.promotePaneToTab(srcTabId, srcPaneId)
  }

  /**
   * Drag a split pane header out of the main window: promote the pane to a tab
   * of its own, then open that tab in a native window. The new tab is not
   * activated locally — it is about to unmount, and flashing it in the main
   * window first would fight the detached window's attach. A single-pane tab
   * has no header, so the fallback only guards stale layouts.
   */
  async function detachPaneToWindow(srcTabId: string, paneId: string): Promise<void> {
    const tab = tabs.value.find(
      (candidate): candidate is TerminalTab =>
        candidate.type === 'terminal' && candidate.paneId === srcTabId
    )
    if (!tab) return
    if (getAllLeaves(tab.layout).length <= 1) {
      await detachedWindows.detachTab(srcTabId)
      return
    }
    const newTabId = await splitPane.promotePaneToTab(srcTabId, paneId, { activate: false })
    if (!newTabId) return
    const opened = await detachedWindows.detachTab(newTabId)
    // Keep the extracted pane reachable when the native window could not open.
    if (!opened) commitLocalActivePane(newTabId)
  }

  function onMergeTabIntoPane(
    srcTabId: string,
    targetPaneId: string,
    direction: 'left' | 'right' | 'top' | 'bottom'
  ) {
    // Mode A: merge whole source tab as subtree into a pane of another tab.
    const dstTab = tabs.value.find(
      (t) => t.type === 'terminal' && !!findLeaf(t.layout, targetPaneId)
    ) as TerminalTab | undefined
    if (!dstTab) return
    if (dstTab.paneId === srcTabId) return // self-loop guard
    void splitPane.moveTabToPane(srcTabId, dstTab.paneId, targetPaneId, direction)
  }

  function onPaneDragHoverSwitch(e: Event) {
    const detail = (e as CustomEvent).detail as { tabId: string } | undefined
    if (!detail?.tabId) return
    // Switch active tab to allow dropping into its panes
    const tab = tabs.value.find((t) => t.paneId === detail.tabId)
    if (!tab) return
    activePaneId.value = tab.paneId
  }

  // Wire up toast notification direct-jump handler
  notif.setGoToPaneHandler((paneId: string) => revealPane(paneId))

  function onTitleChange(paneId: string, title: string) {
    // Find terminal tab containing this leaf pane
    const tab = tabs.value.find((t) => {
      if (t.type !== 'terminal') return false
      return !!findLeaf(t.layout, paneId)
    }) as TerminalTab | undefined
    if (tab) {
      const leaf = findLeaf(tab.layout, paneId)
      if (leaf) {
        leaf.title = title || 'Terminal'
        persist()
      }
    }
  }

  function onShellInfo(paneId: string, shellType: string) {
    // 步骤1：找到终端 Pane 所属的标签页和叶子节点。
    let matchingLeaf: LeafPane | null = null
    for (let tabIndex = 0; tabIndex < tabs.value.length; tabIndex += 1) {
      const candidateTab = tabs.value[tabIndex]
      if (candidateTab.type !== 'terminal') continue
      matchingLeaf = findLeaf(candidateTab.layout, paneId)
      if (matchingLeaf) break
    }
    if (!matchingLeaf || matchingLeaf.shell_type === shellType) return

    // 步骤2：保存后端识别出的 shell，供运行代码等功能生成正确命令。
    matchingLeaf.shell_type = shellType
    persist()
  }

  function onPreviewLink(leafPaneId: string, url: string) {
    const tab = tabs.value.find((t) => {
      if (t.type !== 'terminal') return false
      return !!findLeaf(t.layout, leafPaneId)
    }) as TerminalTab | undefined
    if (!tab) return

    const existing = getAllLeaves(tab.layout).find((l) => paneKind(l) === 'web')
    if (existing) {
      splitPane.focusPane(existing.paneId)
      nextTick(() => webRefs[existing.paneId]?.openFromWebUrl(url))
      return
    }
    void splitPane.insertNonTerminalPane('web', { url })
  }

  function openOrFocusPreview(kind: 'files' | 'web', payload: PreviewOpenPayload = {}) {
    const tabId = activePaneId.value
    if (!tabId) return
    const tab = tabs.value.find((t) => t.paneId === tabId)
    if (!tab || tab.type !== 'terminal') return

    const leaves = getAllLeaves(tab.layout)
    const existing = leaves.find((l) => paneKind(l) === kind)
    if (existing) {
      splitPane.focusPane(existing.paneId)
      return
    }
    const insert: PreviewOpenPayload =
      kind === 'files' ? { path: payload.path ?? (tab.cwd || '') } : { url: payload.url }
    void splitPane.insertNonTerminalPane(kind, insert)
  }

  async function openPluginPane(pluginId: string): Promise<boolean> {
    const tabId = activePaneId.value
    if (!tabId) return false
    const tab = tabs.value.find((t) => t.paneId === tabId)
    if (!tab || tab.type !== 'terminal') return false

    const existing = getAllLeaves(tab.layout).find(
      (l) => paneKind(l) === 'plugin' && l.pluginId === pluginId
    )
    if (existing) {
      splitPane.focusPane(existing.paneId)
      return true
    }
    return splitPane.insertNonTerminalPane('plugin', { pluginId })
  }

  function onFileClick(path: string, line?: number, column?: number, originPaneId?: string) {
    // Resolve relative paths against the pane that emitted the click: a
    // non-active split pane may have a different cwd than the active one.
    const tab =
      (originPaneId ? splitPane.findTabByPaneId(originPaneId) : null) ??
      tabs.value.find((t) => t.paneId === activePaneId.value)
    if (!tab || tab.type !== 'terminal') return

    const existing = getAllLeaves(tab.layout).find((l) => paneKind(l) === 'files')
    if (existing) {
      splitPane.focusPane(existing.paneId)
      nextTick(() =>
        filesRefs[existing.paneId]?.openFromTerminal(path, { line, column }, originPaneId)
      )
      return
    }
    void splitPane
      .insertNonTerminalPane('files', { path }, 'horizontal', originPaneId)
      .then((ok) => {
        if (!ok || (!line && !column)) return
        // insertNonTerminalPane splits the active tab and makes the new pane
        // active; the boot flow only has `path`, so stash the position here.
        const inserted = tabs.value.find((t) => t.paneId === activePaneId.value)
        if (inserted?.type === 'terminal') {
          setPendingFileReveal(inserted.activePaneId, { path, line, column })
        }
      })
  }

  const {
    getSendFn,
    getActiveTerminalRef,
    canRestoreSystemInputFocus,
    focusSystemInput,
    pasteActiveTerminal,
    adjustActiveTerminalFontSize,
    registerTermRef,
  } = useTerminalSendFocus({
    activePaneId,
    tabs,
    termRefs,
    activeTerminalLeaf,
    effectiveMobileInputMode,
    systemActionKeyboardOpen,
    hasActiveTerminalLeaf,
    terminalImeFocused,
    appSettings,
  })

  function onTerminalInsertPath(e: Event) {
    const path = (e as CustomEvent<{ path: string }>).detail?.path
    if (!path) return
    const send = getSendFn()
    if (send) send(shellEscapePath(path) + ' ')
  }

  function onTerminalInsertText(e: Event) {
    const text = (e as CustomEvent<{ text: string }>).detail?.text
    if (!text) return
    const send = getSendFn()
    if (send) send(text)
  }

  function onTerminalRunCode(e: Event) {
    // 步骤1：读取文件路径和当前活动终端。
    const path = (e as CustomEvent<{ path: string }>).detail?.path
    if (!path || !activePaneId.value) return

    let activeTerminalTab: TerminalTab | null = null
    for (let tabIndex = 0; tabIndex < tabs.value.length; tabIndex += 1) {
      const candidateTab = tabs.value[tabIndex]
      if (candidateTab.paneId === activePaneId.value && candidateTab.type === 'terminal') {
        activeTerminalTab = candidateTab
        break
      }
    }
    if (!activeTerminalTab) return

    const activeLeaf = findLeaf(activeTerminalTab.layout, activeTerminalTab.activePaneId)
    const send = getSendFn()
    if (!activeLeaf || !send) return

    if (activeLeaf.shell_type === 'wsl') {
      toast.warning(t('terminal.wslRunCodeUnsupported'))
      return
    }

    // 步骤2：按活动 shell 生成命令，并发送回车立即执行。
    const command = buildRunCodeCommand(path, activeLeaf.shell_type ?? '')
    if (command) send(`${command}\r`)
  }

  // ── Plugin launcher (openPlugin is needed by palette/actions) ─────
  const floatWindows = usePluginFloatWindowsStore()
  const { openPlugin } = usePluginLauncher({
    tabs,
    activeWorkspaceId,
    loadedPlugins,
    syncWs,
    ensureSplitRoot,
    activateTab,
    commitLocalActivePane,
    persist,
    focusActive,
    floatWindows,
    openModePref: (id) => settings.plugin_prefs?.open_modes?.[id] ?? 'tab',
    openPane: openPluginPane,
  })

  // ── Built-in preview floats (files/web) ─────────────────────────────
  const {
    previewFloatContents,
    getPreviewFloatContent,
    openPreviewFloat,
    openPreviewWindow,
    openPreview,
    dockPreviewWindow,
    setupPreviewWindowDockListener,
  } = usePreviewLauncher({
    tabs,
    activeTab,
    activeTerminalLeaf,
    activeTerminalSourcePane,
    floatWindows,
    openOrFocusPreview,
    splitPane,
    t,
    toast,
  })

  useServerSwitchHooks({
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
  })

  const {
    saveTemplateVisible,
    saveTemplateSourceTabId,
    saveTemplateSourceLayout,
    openSaveTemplateDialog,
    onTemplateSaved,
    templatePickerVisible,
    onTemplateApplied,
  } = useTemplateDialogs({ tabs, applyTemplate, t, toast, showShellApiError })

  const { onClosePane, onConfirmClose } = usePaneCloseActions({
    tabs,
    appSettings,
    splitPane,
    closeTab,
    ui,
  })

  const { pluginActivePaneId, pluginActivePaneListeners } = usePluginActivePane(tabs, activePaneId)

  return {
    // stores / shared refs
    tabs,
    activePaneId,
    tabList,
    activeTabType,
    activeTab,
    isBroadcastActive,
    canBroadcast,
    kbVisible,
    settingsOpen,
    authenticated,
    authProbe,
    needsSetup,
    appSettings,
    t,
    locale,
    // keyboard host state
    kbTyping,
    terminalImeFocused,
    mobileInputGuideVisible,
    systemActionKeyboardOpen,
    kbDebugEnabled,
    syncKbDebugFlag,
    imeDebugEnabled,
    syncImeDebugFlag,
    toggleImeDebug,
    keyboardHostRef,
    systemToolbarRef,
    keyboardProviders,
    resolveActiveKeyboardProvider,
    effectiveMobileInputMode,
    activeTerminalLeaf,
    hasActiveTerminalLeaf,
    activeKeyboardProvider,
    keyboardProviderComponent,
    persistentSystemToolbar,
    systemToolbarVisible,
    // terminal / plugin refs
    termRefs,
    filesRefs,
    webRefs,
    outputListeners,
    onSshConnectRef,
    pluginActivePaneId,
    pluginActivePaneListeners,
    lastTerminalCwd,
    // workspaces
    workspaces,
    activeWorkspaceId,
    activeWorkspace,
    activeWorkspacePath,
    activeWorkspaceName,
    matchWorkspace,
    activateWorkspace,
    cancelPendingWorkspaceActivation,
    workspaceIdOfTab: (tab: Tab) => workspaceIdOfTabPure(tab, matchWorkspace),
    activeWorkspaceAbbr,
    activeWorkspaceColor,
    // tab metadata
    visibleTabList,
    contentTabs,
    tabIndicators,
    notificationPaneLabels,
    currentTabIndex,
    currentTabTitle,
    adjustActiveTerminalFontSize,
    // lifecycle
    newTab,
    applyTemplate,
    resolveTab,
    resolveTabWorkspace,
    clearResolvedTabNotifications,
    commitLocalActivePane,
    scrollActiveTabIntoView,
    activateTab,
    revealPane,
    reorderTab,
    onRenameTab,
    requestCloseTab,
    closeTab,
    focusActive,
    // detached windows
    detachTab: detachedWindows.detachTab,
    setupDetachedWindowListener: detachedWindows.setupListener,
    refreshDetachedWindows: detachedWindows.refresh,
    setupPreviewWindowDockListener,
    // overview
    overviewOpen,
    openOverview,
    closeOverview,
    onOverviewActivate,
    onOverviewCloseTab,
    onOverviewCloseTerminal,
    onCloseTabsBulk,
    onOverviewNewTab,
    onOverviewNewTabSsh,
    onOverviewRenameTab,
    // split
    splitPane,
    syncWs,
    sshAuth,
    sshAuthVisible,
    sshAuthHost,
    sshAuthPrompts,
    // send / focus helpers
    getSendFn,
    getActiveTerminalRef,
    canRestoreSystemInputFocus,
    focusSystemInput,
    pasteActiveTerminal,
    // handlers
    onTitleChange,
    onShellInfo,
    onPreviewLink,
    reloadApp,
    openOrFocusPreview,
    openPreview,
    onFileClick,
    onTerminalInsertPath,
    onTerminalInsertText,
    onTerminalRunCode,
    onOpenSettingsRequest,
    onTokenChanged,
    onLoginSuccess,
    onClosePane,
    onConfirmClose,
    registerTermRef,
    genPaneId: randomId,
    tabKey,
    onDividerDragEnd,
    onDropOnTab,
    onDropExtract,
    detachPaneToWindow,
    onMergeTabIntoPane,
    onPaneDragHoverSwitch,
    showShellApiError,
    // plugin
    loadedPlugins,
    loadAll,
    getPluginContext,
    pluginList,
    allCommands,
    openPlugin,
    getPreviewFloatContent,
    openPreviewFloat,
    isMobile,
    // cursor picker
    cursorPickerVisible: cursorPicker.cursorPickerVisible,
    cursorPickerItems: cursorPicker.cursorPickerItems,
    triggerAddCursors: cursorPicker.triggerAddCursors,
    onCursorPickerConfirm: cursorPicker.onCursorPickerConfirm,
    // template dialogs
    saveTemplateVisible,
    saveTemplateSourceTabId,
    saveTemplateSourceLayout,
    openSaveTemplateDialog,
    onTemplateSaved,
    templatePickerVisible,
    onTemplateApplied,
    // cleanup
    clearToastInstance,
    clearActiveReadContext,
    stopForegroundGainSubscription,
    disposePersist,
  }
}
