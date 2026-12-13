// Keyboard-host state owned by the app shell: typing/IME flags, debug
// switches, active-terminal computeds, keyboard provider resolution and the
// pane/session refs the renderer binds to. Extracted from useAppCore.
import { computed, ref, shallowReactive, shallowRef, type Ref } from 'vue'
import type { ComponentPublicInstance } from 'vue'
import { findLeaf, paneKind, type Tab } from '../../types/pane'
import type { MobileInputMode } from '../settings/useSettings'
import {
  initHostKeyboardProviders,
  SYSTEM_KEYBOARD_ID,
  useKeyboardProviders,
} from './useKeyboardProviders'
import {
  isImeDiagnosticsEnabled,
  setImeDiagnosticsEnabled,
  syncImeDiagnosticsFromLocation,
} from '../../utils/imeDiagnostics'
import TerminalPane from '../../components/terminal/TerminalPane.vue'
import type { SshConnectResult } from '../remote/useSshConnectFlow'

export interface KeyboardHostDeps {
  appSettings: { mobile_input_mode: MobileInputMode | null; system_toolbar_mode: string }
  activeTab: Ref<Tab | null | undefined>
  kbVisible: Ref<boolean>
  isMobile: Ref<boolean>
}

export function useKeyboardHostState(deps: KeyboardHostDeps) {
  const { appSettings, activeTab, kbVisible, isMobile } = deps

  // ── Keyboard host state (owned here so useAppCore's terminal-focus helpers
  // can read it; useAppKeyboard consumes these refs and owns the behavior). ──
  const kbTyping = ref(false)
  const terminalImeFocused = ref(false)
  const mobileInputGuideVisible = ref(false)
  const systemActionKeyboardOpen = ref(false)
  const kbDebugEnabled = ref(false)
  function syncKbDebugFlag() {
    kbDebugEnabled.value = /kbdebug/i.test(location.search + location.hash)
  }
  // #ime-debug turns on the gated IME-anchor recorder (utils/imeDiagnostics).
  // Reports for Windows IME bugs can then be captured without DevTools.
  const imeDebugEnabled = ref(false)
  function syncImeDebugFlag() {
    imeDebugEnabled.value = syncImeDiagnosticsFromLocation(location.search, location.hash)
  }
  // The desktop app's URL is not user-editable, so the hash switch has a
  // keyboard twin: Ctrl/Cmd+Shift+Alt+I toggles the recorder + overlay.
  function toggleImeDebug() {
    const next = !isImeDiagnosticsEnabled()
    setImeDiagnosticsEnabled(next)
    imeDebugEnabled.value = next
  }

  initHostKeyboardProviders()
  const { providers: keyboardProviders, resolveActive: resolveActiveKeyboardProvider } =
    useKeyboardProviders()
  const effectiveMobileInputMode = computed<MobileInputMode>(() => {
    const providerId = resolveActiveKeyboardProvider(appSettings.mobile_input_mode)
    return providerId === SYSTEM_KEYBOARD_ID ? 'system' : 'builtin'
  })
  const activeTerminalLeaf = computed(() => {
    const tab = activeTab.value
    if (!tab || tab.type !== 'terminal') return null
    const leaf = findLeaf(tab.layout, tab.activePaneId)
    return leaf && paneKind(leaf) === 'terminal' ? leaf : null
  })
  const hasActiveTerminalLeaf = computed(() => activeTerminalLeaf.value !== null)
  /** Terminal leaf the built-in file-browser float window binds to; null when
   *  the active context is not a terminal pane (split-pane previews, plugin
   *  tabs). */
  const activeTerminalSourcePane = computed(() => activeTerminalLeaf.value?.paneId ?? null)
  const activeKeyboardProvider = computed(() => {
    const providerId = resolveActiveKeyboardProvider(appSettings.mobile_input_mode)
    return keyboardProviders.value.get(providerId)
  })
  const keyboardProviderComponent = computed(() => activeKeyboardProvider.value?.component)
  const persistentSystemToolbar = computed(
    () =>
      effectiveMobileInputMode.value === 'system' &&
      isMobile.value &&
      appSettings.system_toolbar_mode === 'persistent_mobile'
  )
  const systemToolbarVisible = computed(
    () => hasActiveTerminalLeaf.value && (kbVisible.value || persistentSystemToolbar.value)
  )
  const keyboardHostRef = ref<ComponentPublicInstance | null>(null)
  const systemToolbarRef = ref<ComponentPublicInstance | null>(null)

  const termRefs = shallowReactive<Record<string, InstanceType<typeof TerminalPane>>>({})
  const filesRefs = shallowReactive<Record<string, any>>({})
  const webRefs = shallowReactive<Record<string, any>>({})

  const onSshConnectRef = shallowRef<(result: SshConnectResult) => Promise<void>>(async () => {
    throw new Error('onSshConnect not wired')
  })

  return {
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
  }
}
