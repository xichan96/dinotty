<template>
  <SetupPage v-if="!authenticated && needsSetup" @success="onLoginSuccess" />
  <LoginPage v-else-if="!authenticated && authProbe === 'done'" @success="onLoginSuccess" />
  <div v-else-if="!authenticated" class="auth-probe-screen">
    <RefreshCw :size="20" class="auth-probe-spinner" />
  </div>
  <div
    v-else
    id="app-root"
    ref="appRootRef"
    :class="{
      'system-toolbar-docked': effectiveMobileInputMode === 'system' && systemToolbarVisible,
      'system-ime-open': effectiveMobileInputMode === 'system' && systemKeyboardOpen,
    }"
    @mousedown.capture="onAppMouseReplayCapture"
    @click.capture="onAppMouseReplayCapture"
    @touchstart.capture="onAppTouchStartCapture"
  >
    <div class="workbench" :class="workbenchClass" :style="workbenchStyle">
      <AppTabBar
        ref="tabBarRef"
        :core="core"
        :on-new-menu-action="onNewMenuAction"
        :notif="notif"
      />
      <div
        id="tab-content"
        @mousedown.capture="onTabContentMouseDownCapture"
        @pointerdown.capture="onTabContentPointerDownCapture"
        @touchstart.capture="onTabContentTouchStartCapture"
        @touchend="onTerminalTouch"
        @touchcancel.capture="onTabContentTouchCancelCapture"
      >
        <div
          v-for="tab in contentTabs"
          :key="tabKey(tab)"
          class="tab-page"
          :class="{
            active: tab.paneId === activePaneId,
          }"
        >
          <template v-if="tab.type === 'terminal'">
            <SplitContainer
              :layout="tab.layout"
              :active-pane-id="tab.activePaneId"
              :broadcast-mode="tab.broadcastMode"
              :broadcast-activity="tab.broadcastActivity"
              :allow-close="getAllLeaves(tab.layout).length > 1"
              :tab-id="tab.paneId"
              :workspace-id="tab.workspaceId"
              :is-visible="tab.paneId === activePaneId"
              :detach-enabled="detachPanesEnabled"
              @register="registerTermRef"
              @title-change="onTitleChange"
              @shell-info="onShellInfo"
              @focus="(id: string) => splitPane.focusPane(id)"
              @close="(id: string) => onClosePane(tab.paneId, id)"
              @input="(id: string, data: string) => splitPane.onTerminalInput(id, data)"
              @file-click="onFileClick"
              @preview-link="onPreviewLink"
              @link-activate="onLinkActivate"
              @split-horizontal="splitPane.splitPane('horizontal')"
              @split-vertical="splitPane.splitPane('vertical')"
              @toggle-broadcast="splitPane.toggleBroadcast()"
              @new-local-terminal="
                splitPane.splitPane('horizontal', true, activeWorkspacePath ?? undefined)
              "
              @reorder="
                (src: string, tgt: string, pos: DropPosition) =>
                  splitPane.reorderPane(src, tgt, pos)
              "
              @drop-on-tab="
                (srcTab: string, srcPane: string, dstTab: string, pos: DropPosition) =>
                  onDropOnTab(srcTab, srcPane, dstTab, pos)
              "
              @detach-pane="(paneId: string) => detachPaneToWindow(tab.paneId, paneId)"
              @drop-extract="
                (srcTab: string, srcPane: string, idx: number) =>
                  onDropExtract(srcTab, srcPane, idx)
              "
              @divider-drag-end="onDividerDragEnd(tab)"
              @reconnect="onSshReconnect"
            />
          </template>
        </div>
      </div>
    </div>
    <NotificationPanel :pane-labels="notificationPaneLabels" @goto-pane="revealPane" />
    <DropPreview />
    <DetachedWindowDropHint />
    <StatusBar />
    <CommandPalette ref="paletteRef" :commands="paletteCommands" />
    <SettingsPanel
      v-if="settingsMounted"
      :open="settingsOpen"
      @close="settingsOpen = false"
      @token-changed="onTokenChanged"
      @open-about="settingsOpen = true"
    />
    <ConfirmCloseDialog @confirm="onConfirmClose" />
    <ConfirmModal
      :visible="confirmState.visible"
      :title="confirmState.title"
      :message="confirmState.message"
      :confirm-text="confirmState.confirmText"
      :cancel-text="confirmState.cancelText"
      :danger="confirmState.danger"
      @confirm="confirmResolve"
      @cancel="confirmCancel"
    />
    <AlertModal
      :visible="alertState.visible"
      :title="alertState.title"
      :message="alertState.message"
      :confirm-text="alertState.confirmText"
      @confirm="alertResolve"
    />
    <!-- One instance, opened from the Mission Control switcher and the status
         bar alike: two would race over the same roster. It owns its own
         visibility (`managerOpen`), so nothing here has to pass it down. -->
    <ServerManagerDialog />
    <PromptModal
      :visible="promptState.visible"
      :title="promptState.title"
      :default-value="promptState.defaultValue"
      :placeholder="promptState.placeholder"
      :confirm-text="promptState.confirmText"
      :cancel-text="promptState.cancelText"
      @confirm="promptResolve"
      @cancel="promptCancel"
    />
    <WindowCloseDialog
      :visible="windowCloseConfirmVisible"
      :can-hide-to-tray="desktopLifecycle.capabilities.value.canHideToTray"
      :title="t('confirm.closeWindowTitle')"
      :message="
        desktopLifecycle.capabilities.value.canHideToTray
          ? t('confirm.closeWindowMessage')
          : t('confirm.closeWindowMessageNoTray')
      "
      :hide-text="t('confirm.closeWindowHide')"
      :quit-text="t('confirm.closeWindowQuit')"
      :cancel-text="t('confirm.closeWindowCancel')"
      @hide="onWindowCloseHide"
      @quit="onWindowCloseQuit"
      @cancel="onWindowCloseCancel"
    />

    <TrayVisibilityDialog
      :visible="trayVisibilityDialogVisible"
      :title="t('traySetup.title')"
      :message="t('traySetup.message')"
      :open-settings-text="t('traySetup.openSettings')"
      :confirm-text="t('traySetup.confirmAndHide')"
      :cancel-text="t('traySetup.cancel')"
      @open-settings="onOpenSystemTraySettings"
      @confirm="onTrayVisibilityConfirmed"
      @cancel="onTrayVisibilityCancel"
    />

    <CommandBookmarks ref="bookmarksRef" :get-send-fn="getSendFn" :create-tab="newTab" />

    <SshHostsPanel ref="sshPanelRef" @connect="onSshConnect" />

    <SshAuthPromptDialog
      v-if="sshAuthVisible"
      :host="sshAuthHost"
      :prompts="sshAuthPrompts"
      @submit="onSshAuthSubmit"
      @cancel="onSshAuthCancel"
    />

    <component
      :is="keyboardProviderComponent"
      v-if="keyboardProviderComponent"
      ref="keyboardHostRef"
      :ctx="keyboardCtx"
    />

    <MobileKeyboard v-else-if="effectiveMobileInputMode === 'builtin'" :ctx="keyboardCtx" />

    <SystemKeyboardToolbar
      v-if="effectiveMobileInputMode === 'system'"
      ref="systemToolbarRef"
      :ctx="keyboardCtx"
      :visible="systemToolbarVisible"
      :action-open="systemActionKeyboardOpen"
      @update:action-open="onSystemActionKeyboardChange"
    />

    <MobileInputGuide
      :visible="mobileInputGuideVisible"
      @choose="onMobileInputGuideChoose"
      @close="mobileInputGuideVisible = false"
    />

    <KbDebugOverlay v-if="kbDebugEnabled" />
    <ImeDebugOverlay v-if="imeDebugEnabled" />

    <KbToggleButton
      v-show="
        (appSettings.show_virtual_keyboard || hasOpenGuard(appSettings.keyboard_guard_mode)) &&
        hasActiveTerminalLeaf &&
        !systemToolbarVisible &&
        !mobileInputGuideVisible
      "
      :visible="kbVisible"
      @toggle="toggleTerminalKeyboard"
    />

    <WorkspaceOverview
      v-if="overviewMounted"
      :visible="overviewOpen"
      :active-pane-id="activePaneId"
      :term-refs="termRefs"
      :indicators="tabIndicators"
      @close="closeOverview"
      @activate="onOverviewActivate"
      @close-tab="onOverviewCloseTab"
      @close-tabs="onCloseTabsBulk"
      @close-terminal="onOverviewCloseTerminal"
      @new-tab="onOverviewNewTab"
      @new-tab-ssh="onOverviewNewTabSsh"
      @rename-tab="onOverviewRenameTab"
    />

    <MultiSelectPicker
      :visible="cursorPickerVisible"
      :title="t('palette.addCursors')"
      :items="cursorPickerItems"
      @confirm="onCursorPickerConfirm"
      @cancel="cursorPickerVisible = false"
    />

    <SaveTemplateDialog
      :visible="saveTemplateVisible"
      :source-tab-id="saveTemplateSourceTabId"
      :source-layout="saveTemplateSourceLayout"
      @close="saveTemplateVisible = false"
      @saved="onTemplateSaved"
    />

    <TemplatePicker
      :visible="templatePickerVisible"
      :workspace-id="activeWorkspaceId"
      @close="templatePickerVisible = false"
      @apply="onTemplateApplied"
    />

    <OnboardingTour />
  </div>
  <PluginOverlayHost v-if="authenticated" :get-plugin-context="getPluginContext" />
  <PluginFloatWindowHost
    v-if="authenticated"
    :get-plugin-context="getPluginContext"
    :get-preview-content="getPreviewFloatContent"
    :workspace-id="activeWorkspaceId ?? undefined"
  />
  <!-- Lazy so Monaco only loads once a viewer request actually needs the overlay. -->
  <FileViewerOverlay v-if="authenticated && fileViewerRequest" />
</template>

<script setup lang="ts">
import {
  ref,
  computed,
  watch,
  defineAsyncComponent,
  onMounted,
  onBeforeUnmount,
  nextTick,
} from 'vue'
import TabBar from './components/terminal/TabBar.vue'
import CommandPalette from './components/command/CommandPalette.vue'
import CommandBookmarks from './components/command/CommandBookmarks.vue'
import SshHostsPanel from './components/ssh/SshHostsPanel.vue'
import SshAuthPromptDialog from './components/ssh/SshAuthPromptDialog.vue'
import NotificationPanel from './components/notification/NotificationPanel.vue'
import DropPreview from './components/split/DropPreview.vue'
import DetachedWindowDropHint from './components/terminal/DetachedWindowDropHint.vue'
import SplitContainer from './components/split/SplitContainer.vue'
import StatusBar from './components/terminal/StatusBar.vue'
const SettingsPanel = defineAsyncComponent(() => import('./components/SettingsPanel.vue'))
import ConfirmCloseDialog from './components/ui/ConfirmCloseDialog.vue'
import ConfirmModal from './components/ui/ConfirmModal.vue'
import AlertModal from './components/ui/AlertModal.vue'
import ServerManagerDialog from './components/server/ServerManagerDialog.vue'
import PromptModal from './components/ui/PromptModal.vue'
import WindowCloseDialog from './components/ui/WindowCloseDialog.vue'
import TrayVisibilityDialog from './components/ui/TrayVisibilityDialog.vue'
import MultiSelectPicker from './components/ui/MultiSelectPicker.vue'
import SaveTemplateDialog from './components/ui/SaveTemplateDialog.vue'
import TemplatePicker from './components/ui/TemplatePicker.vue'
import PluginOverlayHost from './components/plugin/PluginOverlayHost.vue'
import PluginFloatWindowHost from './components/plugin/PluginFloatWindowHost.vue'
const WorkspaceOverview = defineAsyncComponent(
  () => import('./components/overview/WorkspaceOverview.vue')
)
const FileViewerOverlay = defineAsyncComponent(
  () => import('./components/preview/FileViewerOverlay.vue')
)
import MobileKeyboard from './components/keyboard/MobileKeyboard.vue'
import SystemKeyboardToolbar from './components/keyboard/SystemKeyboardToolbar.vue'
import MobileInputGuide from './components/keyboard/MobileInputGuide.vue'
import KbDebugOverlay from './components/keyboard/KbDebugOverlay.vue'
import ImeDebugOverlay from './components/terminal/ImeDebugOverlay.vue'
import KbToggleButton from './components/keyboard/KbToggleButton.vue'
import LoginPage from './components/LoginPage.vue'
import SetupPage from './components/SetupPage.vue'
import { useFileViewerPresenter } from './composables/workspace/useFileViewerPresenter'
import { useTabPlacement } from './composables/layout/useTabPlacement'
import { confirmState, confirmResolve, confirmCancel } from './composables/ui/useConfirm'
import { alertState, alertResolve } from './composables/ui/useAlert'
import { promptState, promptResolve, promptCancel } from './composables/ui/usePrompt'
import {
  getApiBase,
  checkTokenConfigured,
  fetchAutoToken,
  validateToken,
  apiUrl,
  authFetch,
} from './composables/shared/apiBase'
import { reconcileActiveServer } from './composables/remote/useRemoteServers'
import { useToast } from 'vue-toastification'
import {
  useNotification,
  disposeNotificationPresentationScheduler,
} from './composables/notification/useNotification'
import { initMonitorHistory } from './composables/system/useMonitor'
import { apiListTabs } from './composables/layout/useTabApi'
import {
  getAllLeaves,
  findLeaf,
  ensureSplitRoot,
  parsePaneLayout,
  type TerminalTab,
  type DropPosition,
} from './types/pane'
import { initializePaneMru } from './types/paneMru'
import { hasOpenGuard } from './utils/keyboardGuardMode'
import { storeToRefs } from 'pinia'
import { useSessionStore } from './stores/sessionStore'
import { useUiStore } from './stores/uiStore'
import { useSettingsStore } from './stores/settingsStore'
import { useTabPersistence } from './composables/layout/useTabPersistence'
import { useDesktopLifecycle } from './composables/app/useDesktopLifecycle'
import { useDockTargetReporter } from './composables/ui/useDockTargetReporter'
import { useAppCore } from './composables/app/useAppCore'
import { isTauri } from './composables/app/useTransport'
import { useSettingsSync } from './composables/settings/useSettingsSync'
import { useAppActions } from './composables/app/useAppActions'
import { useAppKeyboard } from './composables/keyboard/useAppKeyboard'
import { useAppConnectivity } from './composables/app/useAppConnectivity'
import { useAppTauri } from './composables/app/useAppTauri'
import { usePluginBridge } from './composables/plugin/usePluginBridge'
import { loadLocalePacks } from './composables/settings/useLocalePacks'
import { loadThemePacks } from './composables/settings/useThemePacks'
import { Settings, Bell, Ellipsis, Radar, RefreshCw, FolderTree, Globe } from 'lucide-vue-next'
import AppTabBar from './components/AppTabBar.vue'
import OnboardingTour from './components/onboarding/OnboardingTour.vue'
import { maybeAutoStartOnboardingTour } from './composables/onboarding/useOnboardingTour'

// ── Stores & shared app services ────────────────────────────────
const session = useSessionStore()
const { tabs, activePaneId } = storeToRefs(session)
const ui = useUiStore()
const settingsStore = useSettingsStore()

// The first-run tour needs the authenticated shell and at least one tab (its
// first step points at the terminal). It is a no-op on later launches.
watch(
  [() => ui.authenticated, () => ui.authProbe, () => tabs.value.length, () => activePaneId.value],
  ([authenticatedNow, authProbeNow, , activeId]) => {
    const active = tabs.value.find((tab) => tab.paneId === activeId)
    if (authenticatedNow && authProbeNow === 'done' && active?.type === 'terminal') {
      maybeAutoStartOnboardingTour()
    }
  },
  { immediate: true }
)

const { persist, persistNow, dispose: disposePersist } = useTabPersistence({ tabs, activePaneId })

const desktopLifecycle = useDesktopLifecycle({
  persistNow,
  saveSettings: () => settingsStore.save(),
})
const toast = useToast()
const notif = useNotification()

// Owns the always-on settings side effects (theme/text/autosave/refetch-on-open)
// so they survive SettingsPanel being lazy-mounted.
useSettingsSync()

// Lazy-mount the settings panel on first open; it stays mounted afterwards
// (close is CSS-driven) so subsequent opens are instant.
const settingsMounted = ref(false)
watch(
  () => ui.settingsOpen,
  (v) => {
    if (v) settingsMounted.value = true
  }
)

// ── App-layer template refs & local dialog state ────────────────
const windowCloseConfirmVisible = ref(false)
const lastTabCloseShortcutAt = ref(0)
const trayVisibilityDialogVisible = ref(false)
let disposeDetachedListener: (() => void) | undefined
let disposePreviewDockListener: (() => void) | undefined
let disposeDockTargetReporter: (() => void) | undefined

// ── Tab bar placement (device-scoped; never written to the server settings) ──
const tabPlacement = useTabPlacement()
const workbenchClass = computed(() => [
  `placement-${tabPlacement.mode.value}`,
  { 'is-vertical': tabPlacement.isVertical.value },
])
const workbenchStyle = computed(() => ({
  '--tab-sidebar-width': `${tabPlacement.sidebarWidth.value}px`,
}))

const appRootRef = ref<HTMLElement | null>(null)
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const tabBarRef = ref<any>(null)
const paletteRef = ref<InstanceType<typeof CommandPalette>>()
const bookmarksRef = ref<InstanceType<typeof CommandBookmarks>>()
const sshPanelRef = ref<InstanceType<typeof SshHostsPanel>>()

// ── Orchestration composables (core → actions → keyboard → connectivity → tauri → bridge) ──
const core = useAppCore({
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
})
const actions = useAppActions({
  core,
  paletteRef,
  bookmarksRef,
  sshPanelRef,
  lastTabCloseShortcutAt,
  toast,
})

const keyboard = useAppKeyboard({ core, actions, settingsStore, bookmarksRef, appRootRef })
const connectivity = useAppConnectivity({ core, sshPanelRef, persist })
const tauri = useAppTauri({
  desktopLifecycle,
  toast,
  windowCloseConfirmVisible,
  trayVisibilityDialogVisible,
  lastTabCloseShortcutAt,
})
const bridge = usePluginBridge({ core })
// Main window only: turns `open_file_viewer` into a native window or the overlay.
const { request: fileViewerRequest } = useFileViewerPresenter()

// ── Re-exports for the template ─────────────────────────────────
const {
  authenticated,
  needsSetup,
  authProbe,
  appSettings,
  t,
  kbVisible,
  settingsOpen,
  effectiveMobileInputMode,
  systemToolbarVisible,
  hasActiveTerminalLeaf,
  systemActionKeyboardOpen,
  mobileInputGuideVisible,
  kbDebugEnabled,
  imeDebugEnabled,
  keyboardProviderComponent,
  keyboardHostRef,
  systemToolbarRef,
  activeTabType,
  visibleTabList,
  contentTabs,
  tabIndicators,
  notificationPaneLabels,
  currentTabIndex,
  currentTabTitle,
  activeWorkspaceId,
  activeWorkspaceAbbr,
  activeWorkspaceColor,
  activeWorkspacePath,
  isMobile,
  canBroadcast,
  isBroadcastActive,
  pluginList,
  newTab,
  activateTab,
  closeTab,
  requestCloseTab,
  detachTab,
  setupDetachedWindowListener,
  setupPreviewWindowDockListener,
  refreshDetachedWindows,
  onCloseTabsBulk,
  reorderTab,
  onRenameTab,
  openOverview,
  openSaveTemplateDialog,
  templatePickerVisible,
  splitPane,
  openPreview,
  reloadApp,
  onTokenChanged,
  onLoginSuccess,
  onClosePane,
  onConfirmClose,
  onTitleChange,
  onShellInfo,
  onPreviewLink,
  onFileClick,
  onDividerDragEnd,
  onDropOnTab,
  onDropExtract,
  detachPaneToWindow,
  onMergeTabIntoPane,
  onPaneDragHoverSwitch,
  onTerminalInsertPath,
  onTerminalInsertText,
  onTerminalRunCode,
  onOpenSettingsRequest,
  registerTermRef,
  tabKey,
  termRefs,
  revealPane,
  getSendFn,
  getPluginContext,
  getPreviewFloatContent,
  syncWs,
  sshAuthVisible,
  sshAuthHost,
  sshAuthPrompts,
  overviewOpen,
  closeOverview,
  onOverviewActivate,
  onOverviewCloseTab,
  onOverviewCloseTerminal,
  onOverviewNewTab,
  onOverviewNewTabSsh,
  onOverviewRenameTab,
  cursorPickerVisible,
  cursorPickerItems,
  onCursorPickerConfirm,
  saveTemplateVisible,
  saveTemplateSourceTabId,
  saveTemplateSourceLayout,
  onTemplateSaved,
  onTemplateApplied,
  loadAll,
  focusActive,
  syncKbDebugFlag,
  syncImeDebugFlag,
  toggleImeDebug,
  clearToastInstance,
  clearActiveReadContext,
  stopForegroundGainSubscription,
} = core

/** Tearing a split pane off by dragging its header out of the window is
 *  desktop-only: mobile/web have no native window to open. */
const detachPanesEnabled = computed(() => isTauri() && !isMobile.value)

// Lazy-mount the Mission Control overview on first open; stays mounted
// afterwards so re-opens are instant.
const overviewMounted = ref(false)
watch(overviewOpen, (v) => {
  if (v) overviewMounted.value = true
})

const { paletteCommands, onGlobalKeydown, hostClipboardPaste } = actions

// Desktop builds have no editable URL, so the #ime-debug switch also has a
// hotkey. Only toggles the opt-in recorder + overlay; inert otherwise.
function onImeDebugHotkey(e: KeyboardEvent) {
  if (!(e.ctrlKey || e.metaKey) || !e.shiftKey || !e.altKey || e.code !== 'KeyI') return
  // Capture-phase: keep the chord away from xterm's textarea so it does not
  // also reach the PTY as Ctrl+I (Tab).
  e.preventDefault()
  e.stopPropagation()
  toggleImeDebug()
}

const {
  systemKeyboardOpen,
  keyboardCtx,
  disposeViewport,
  disposePanLock,
  toggleTerminalKeyboard,
  onSystemActionKeyboardChange,
  onMobileInputGuideChoose,
  onTabContentMouseDownCapture,
  onTabContentPointerDownCapture,
  onTabContentTouchStartCapture,
  onTabContentTouchCancelCapture,
  onTerminalTouch,
  onLinkActivate,
  onTerminalScroll,
  onDocumentFocusIn,
  onWindowFocus,
  onAppMouseReplayCapture,
  onAppTouchStartCapture,
} = keyboard

const { onSshConnect, onSshReconnect, onSshAuthSubmit, onSshAuthCancel, onNewMenuAction } =
  connectivity

const {
  setupTauriWindowClose,
  onWindowCloseHide,
  onWindowCloseQuit,
  onWindowCloseCancel,
  onOpenSystemTraySettings,
  onTrayVisibilityConfirmed,
  onTrayVisibilityCancel,
  disposeTauriWindowClose,
} = tauri

const { pluginNotifyBridge } = bridge

onMounted(async () => {
  setupTauriWindowClose()
  disposeDetachedListener = setupDetachedWindowListener()
  // Preview windows merged onto the main window insert into the current
  // workspace and then close themselves.
  disposePreviewDockListener = setupPreviewWindowDockListener()
  // Detached windows ask for the tab-bar rectangle while their title bar is
  // being dragged; it is the only valid recall target.
  disposeDockTargetReporter = useDockTargetReporter()
  syncKbDebugFlag()
  window.addEventListener('hashchange', syncKbDebugFlag)
  syncImeDebugFlag()
  window.addEventListener('hashchange', syncImeDebugFlag)
  document.addEventListener('keydown', onImeDebugHotkey, true)
  await desktopLifecycle.setup()
  document.addEventListener('keydown', onGlobalKeydown)
  document.addEventListener('focusin', onDocumentFocusIn)
  document.addEventListener('terminal-scroll', onTerminalScroll)
  window.addEventListener('focus', onWindowFocus)
  window.addEventListener('terminal-insert-path', onTerminalInsertPath)
  window.addEventListener('terminal-insert-text', onTerminalInsertText)
  window.addEventListener('terminal-run-code', onTerminalRunCode)
  window.addEventListener('dinotty:open-settings', onOpenSettingsRequest)
  window.addEventListener('pane-drag-hover-switch', onPaneDragHoverSwitch)
  try {
    if (authenticated.value) {
      await getApiBase()
      // A device can keep a roster id in localStorage after that entry is
      // deleted. Every API call would then carry `/__srv/<id>` and the hub's
      // relay would 404/403 it, so reset before settings and tabs load.
      await reconcileActiveServer()
      // The Rust process may still own detached windows from before a reload.
      // Rebuild the filter before sync WS/REST deliver tabs, so those panes
      // never mount in the main window first.
      await refreshDetachedWindows()
      // Packs live on the server, so this can only run once we know where the
      // server is and that we may talk to it. Deliberately not awaited: a
      // missing or slow route must not hold up the first paint, and until it
      // lands the UI renders with the builtin locales.
      void loadLocalePacks()
      // Installed themes live on the server too, so a device may be showing one.
      // Deliberately not awaited: an unreachable route must not hold up the
      // first paint. `effectiveTheme` reads the list reactively, and
      // `useSettingsSync` already watches it, so a late arrival still lands —
      // no explicit re-apply needed here.
      void loadThemePacks()
      await settingsStore.load()
      void syncWs.connectSyncWS()
      initMonitorHistory()
      void loadAll()
      // Fallback: if sync WS hasn't delivered tabs within 3s, load via REST
      setTimeout(async () => {
        if (tabs.value.length === 0 && !syncWs.isConnected()) {
          try {
            const data = await apiListTabs()
            for (const tab of data.tabs) {
              if (tabs.value.some((t) => t.paneId === tab.tab_id)) continue
              const layout = ensureSplitRoot(
                parsePaneLayout(tab.layout) ?? {
                  type: 'leaf',
                  paneId: tab.pane_id,
                  title: 'Terminal',
                  ratio: 1,
                  zoomed: false,
                }
              )
              tabs.value.push({
                type: 'terminal',
                paneId: tab.tab_id,
                layout,
                activePaneId: tab.active_pane_id ?? tab.pane_id,
                paneMru: initializePaneMru(
                  getAllLeaves(layout).map((leaf) => leaf.paneId),
                  tab.active_pane_id ?? tab.pane_id
                ),
                broadcastMode: false,
                broadcastActivity: 0,
                connectionId: tab.connection_id,
              })
            }
            if (data.active_pane_id) {
              const targetTab = tabs.value.find((t) => {
                if (t.type !== 'terminal') return false
                return !!findLeaf(t.layout, data.active_pane_id!)
              }) as TerminalTab | undefined
              if (targetTab) {
                activePaneId.value = targetTab.paneId
              }
            }
            if (tabs.value.length > 0 && !activePaneId.value) {
              activePaneId.value = tabs.value[0].paneId
            }
            persist()
            nextTick(() => focusActive())
          } catch (e) {
            console.warn('[sync] REST fallback failed:', e)
          }
        }
      }, 3000)
    } else {
      // Not yet authenticated
      await getApiBase()
      const { configured, serverMode, localAccess } = await checkTokenConfigured()
      if (localAccess) {
        // Loopback-bound server: this browser is on the host, token auth is
        // bypassed server-side, so enter directly.
        await onLoginSuccess()
      } else if (!configured) {
        // First-time setup: show setup page (server mode only)
        needsSetup.value = true
      } else if (!serverMode) {
        // Desktop mode: honor an existing cookie session first (e.g. LAN
        // access after manual login). Fall back to loopback auto-token only
        // when the cookie is absent/invalid.
        let cookieOk = false
        try {
          const res = await authFetch(apiUrl('/api/settings'))
          cookieOk = res.ok
        } catch {
          // network error - fall through to auto-token
        }
        if (cookieOk) {
          await onLoginSuccess()
        } else {
          const autoToken = await fetchAutoToken()
          if (autoToken) {
            const r = await validateToken(autoToken)
            if (r.ok) {
              await onLoginSuccess()
            }
          }
        }
      } else {
        // Server mode: check if session cookie is still valid
        try {
          const res = await authFetch(apiUrl('/api/settings'))
          if (res.ok) {
            await onLoginSuccess()
          }
          // else: show LoginPage (default state)
        } catch {
          // Network error — show LoginPage
        }
      }
    }
  } finally {
    ui.markAuthProbeDone()
  }
})

onBeforeUnmount(() => {
  disposeDetachedListener?.()
  disposePreviewDockListener?.()
  disposePreviewDockListener = undefined
  disposeDockTargetReporter?.()
  disposeDockTargetReporter = undefined
  hostClipboardPaste.dispose()
  stopForegroundGainSubscription()
  pluginNotifyBridge.dispose()
  disposeNotificationPresentationScheduler()
  clearActiveReadContext()
  clearToastInstance()
  disposePersist()
  desktopLifecycle.dispose()
  disposeTauriWindowClose()
  document.removeEventListener('keydown', onGlobalKeydown)
  document.removeEventListener('focusin', onDocumentFocusIn)
  document.removeEventListener('terminal-scroll', onTerminalScroll)
  window.removeEventListener('focus', onWindowFocus)
  window.removeEventListener('terminal-insert-path', onTerminalInsertPath)
  window.removeEventListener('terminal-insert-text', onTerminalInsertText)
  window.removeEventListener('terminal-run-code', onTerminalRunCode)
  window.removeEventListener('dinotty:open-settings', onOpenSettingsRequest)
  window.removeEventListener('pane-drag-hover-switch', onPaneDragHoverSwitch)
  window.removeEventListener('hashchange', syncKbDebugFlag)
  window.removeEventListener('hashchange', syncImeDebugFlag)
  document.removeEventListener('keydown', onImeDebugHotkey, true)
  disposeViewport()
  disposePanLock()
  syncWs.closeWs()
})
</script>

<style src="./App.css"></style>
