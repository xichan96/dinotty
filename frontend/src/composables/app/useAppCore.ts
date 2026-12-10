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
import { randomId } from '../../utils/id'
import TabBar from '../../components/terminal/TabBar.vue'
import type { TabInfo } from '../../components/terminal/TabBar.vue'
import TerminalPane from '../../components/terminal/TerminalPane.vue'
import type { Tab } from '../../types/pane'
import { getAllLeaves, findLeaf, ensureSplitRoot } from '../../types/pane'
import { createFrozenSendFn, type SendDataFn } from '../../utils/frozenSend'
import { setTauriWindowTitle, updateDocumentTitle } from '../../utils/windowTitle'
import { getApiBase, markCookieAuthenticated } from '../shared/apiBase'
import { isTauri, tauriInvoke } from './useTransport'
import { isTouchDevice, setKbTypingLock } from '../terminal/useTerminal'
import { useI18n } from '../settings/useI18n'
import { hasOpenGuard } from '../../utils/keyboardGuardMode'
import {
  isImeDiagnosticsEnabled,
  setImeDiagnosticsEnabled,
  syncImeDiagnosticsFromLocation,
} from '../../utils/imeDiagnostics'
import { FOCUS_ACTIVE_KEY } from '../ui/useFocusActive'
import { useSshAuth } from '../remote/useSshAuth'
import type { SshConnectResult } from '../remote/useSshConnectFlow'
import { useCursorPicker } from '../workspace/useCursorPicker'
import { useOverviewCallbacks } from '../layout/useOverviewCallbacks'
import { markServerVerified, reconcileActiveServer, useRemoteServers } from '../remote/useRemoteServers'
import { useNotificationPresentation } from '../notification/useNotificationPresentation'
import {
  setToastInstance,
  setActiveReadContext,
  evaluateActiveRead,
  aggregateSeverity,
} from '../notification/useNotification'
import { getIsAppForeground, onAppForegroundGain } from './useAppForeground'
import { usePluginLoader, handlePluginChanged } from '../plugin/usePluginLoader'
import { usePluginLauncher } from '../plugin/usePluginLauncher'
import { usePluginFloatWindowsStore } from '../../stores/pluginFloatWindows'
import { settings } from '../settings/useSettings'
import { useTabLifecycle } from '../layout/useTabLifecycle'
import { useDetachedWindows } from '../layout/useDetachedWindows'
import { usePreviewLauncher } from '../workspace/usePreviewLauncher'
import { useServerSwitchHooks } from '../remote/useServerSwitchHooks'
import { useKeyboardHostState } from '../keyboard/useKeyboardHostState'
import { useTemplateDialogs } from '../workspace/useTemplateDialogs'
import { usePaneCloseActions } from '../layout/usePaneCloseActions'
import { usePluginActivePane } from '../plugin/usePluginActivePane'
import { useTerminalSendFocus } from '../terminal/useTerminalSendFocus'
import { useAppShellCallbacks } from './useAppShellCallbacks'
import { useAppTabDrag } from '../layout/useAppTabDrag'
import { useAppPaneActions } from '../layout/useAppPaneActions'
import { tabKey } from '../../utils/tabKey'
import type { PreviewDockRequest } from '../workspace/previewWindowBridge'
import { setMcSender, sendMcOp, useMissionControlState } from '../layout/useMissionControlState'
import { ensureCapabilities } from '../remote/serverCapabilities'
import { useSplitPane } from '../layout/useSplitPane'
import { useSyncWebSocket, setPluginChangedHandler } from '../sync/useSyncWebSocket'
import type { SyncClientMsg } from '../../types/protocol'
import { workspaceIdFromPaneId } from '../../utils/pluginPaneId'
import {
  buildNotificationPaneLabels,
  buildTabIndicators,
  visibleTabs,
  workspaceIdOfTab as workspaceIdOfTabPure,
} from '../../utils/appTabPresentation'
import {
  initMonitorHistory,
  monitorData,
  cpuHistory,
  memHistory,
  netRxHistory,
  netTxHistory,
  gpuUtilHistory,
  gpuMemHistory,
} from '../system/useMonitor'
import {
  registerServerTargetResolver,
  registerSwitchReconnect,
  registerSwitchTeardown,
} from '../remote/activeServer'
import { activeServerIdRef, closeAllFloatWindows, closeServerPicker } from '../remote/serverPicker'
import { refreshPluginPreview } from '../workspace/useTabPreview'
import { useIsMobile } from '../ui/useIsMobile'
import { useWorkspaces, DEFAULT_WORKSPACE_ID, toActiveWorkspaceId } from '../workspace/useWorkspaces'
import { resolveAbbr, resolveColor } from '../../utils/workspaceIcon'
import { canFixShellErrorInSettings, shellErrorMessage } from '../../utils/shellError'
import {
  initHostKeyboardProviders,
  SYSTEM_KEYBOARD_ID,
  useKeyboardProviders,
} from '../keyboard/useKeyboardProviders'
import type { MobileInputMode } from '../settings/useSettings'
import { useSessionStore } from '../../stores/sessionStore'
import { useUiStore } from '../../stores/uiStore'
import { useSettingsStore } from '../../stores/settingsStore'
import { useDetachedWindowsStore } from '../../stores/detachedWindowsStore'
import { useDesktopLifecycle } from './useDesktopLifecycle'
import { useNotification } from '../notification/useNotification'
import { useToast } from 'vue-toastification'
import { storeToRefs } from 'pinia'

export {
  activeServerIdRef,
  serverPickerOpen,
  toggleServerPicker,
  closeServerPicker,
  closeAllFloatWindows,
} from '../remote/serverPicker'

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

  const {
    onDividerDragEnd,
    onDropOnTab,
    onDropExtract,
    detachPaneToWindow,
    onMergeTabIntoPane,
    onPaneDragHoverSwitch,
  } = useAppTabDrag({
    tabs,
    activePaneId,
    persist,
    sendLayoutSync: syncWs.sendLayoutSync,
    splitPane,
    detachedWindows,
    commitLocalActivePane,
  })

  // Wire up toast notification direct-jump handler
  notif.setGoToPaneHandler((paneId: string) => revealPane(paneId))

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

  const {
    onTitleChange,
    onShellInfo,
    onPreviewLink,
    openOrFocusPreview,
    openPluginPane,
    onFileClick,
    onTerminalInsertPath,
    onTerminalInsertText,
    onTerminalRunCode,
  } = useAppPaneActions({
    tabs,
    activePaneId,
    splitPane,
    filesRefs,
    webRefs,
    persist,
    getSendFn,
    toast,
    t,
  })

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
