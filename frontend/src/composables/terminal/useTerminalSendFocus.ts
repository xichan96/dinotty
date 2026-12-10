// Send/focus helpers for the active terminal: broadcast-aware frozen send,
// active terminal ref, system-input focus restoration and paste.
import type { Ref } from 'vue'
import { findLeaf, getAllLeaves, paneKind, type LeafPane, type Tab } from '../../types/pane'
import { createFrozenSendFn, type SendDataFn } from '../../utils/frozenSend'
import { isTouchDevice } from '../../utils/terminalInput'
import { hasOpenGuard, type KeyboardGuardMode } from '../../utils/keyboardGuardMode'
import { setKbTypingLock } from './terminalFocus'
import {
  FONT_SIZE_MAX,
  FONT_SIZE_MIN,
  getEffectiveText,
  setOverride,
} from '../settings/useDeviceTextSettings'
import type { MobileInputMode } from '../settings/useSettings'
import TerminalPane from '../../components/terminal/TerminalPane.vue'

export interface SendFocusDeps {
  activePaneId: Ref<string | null>
  tabs: Ref<Tab[]>
  termRefs: Record<string, InstanceType<typeof TerminalPane> | undefined>
  activeTerminalLeaf: Ref<LeafPane | null | undefined>
  effectiveMobileInputMode: Ref<MobileInputMode>
  systemActionKeyboardOpen: Ref<boolean>
  hasActiveTerminalLeaf: Ref<boolean>
  terminalImeFocused: Ref<boolean>
  appSettings: { keyboard_guard_mode: KeyboardGuardMode }
}

export function useTerminalSendFocus(deps: SendFocusDeps) {
  const { activePaneId, tabs, termRefs, activeTerminalLeaf, terminalImeFocused } = deps

  function getSendFn(): SendDataFn | null {
    if (!activePaneId.value) return null
    const tab = tabs.value.find((item) => item.paneId === activePaneId.value)
    if (!tab || tab.type !== 'terminal') return null
    const activeLeaf = findLeaf(tab.layout, tab.activePaneId)
    if (!activeLeaf || paneKind(activeLeaf) !== 'terminal') return null
    const paneId = activeLeaf.paneId
    if (!termRefs[paneId]) return null
    const broadcastMode = tab.broadcastMode
    const frozenLeaves = broadcastMode
      ? getAllLeaves(tab.layout).filter((leaf) => paneKind(leaf) === 'terminal')
      : []
    const recipientIds = [
      paneId,
      ...frozenLeaves.filter((leaf) => leaf.paneId !== paneId).map((leaf) => leaf.paneId),
    ]
    return createFrozenSendFn(
      recipientIds.map((recipientId) =>
        recipientId === paneId
          ? (data: string) => termRefs[recipientId]?.sendData(data)
          : (data: string) => termRefs[recipientId]?.sendData(data, true)
      ),
      broadcastMode && recipientIds.length > 1 ? () => tab.broadcastActivity++ : undefined
    )
  }

  function getActiveTerminalRef(): InstanceType<typeof TerminalPane> | null {
    const paneId = activeTerminalLeaf.value?.paneId
    return paneId ? (termRefs[paneId] ?? null) : null
  }

  function canRestoreSystemInputFocus() {
    return !(
      isTouchDevice() &&
      deps.effectiveMobileInputMode.value === 'system' &&
      hasOpenGuard(deps.appSettings.keyboard_guard_mode) &&
      !terminalImeFocused.value
    )
  }

  function focusSystemInput(authorizeOpen = false) {
    if (
      deps.effectiveMobileInputMode.value !== 'system' ||
      deps.systemActionKeyboardOpen.value ||
      !deps.hasActiveTerminalLeaf.value ||
      (!authorizeOpen && !canRestoreSystemInputFocus())
    )
      return
    terminalImeFocused.value = true
    setKbTypingLock(false)
    getActiveTerminalRef()?.focus()
  }

  function adjustActiveTerminalFontSize(delta: number) {
    const term = getActiveTerminalRef()
    if (!term) return
    const newSize = Math.max(
      FONT_SIZE_MIN,
      Math.min(FONT_SIZE_MAX, getEffectiveText().font_size + delta)
    )
    setOverride('font_size', newSize)
  }

  function registerTermRef(paneId: string, el: InstanceType<typeof TerminalPane> | null) {
    if (el) termRefs[paneId] = el
    else delete termRefs[paneId]
  }

  function pasteActiveTerminal(text: string) {
    if (!text) return
    getActiveTerminalRef()?.pasteFromClipboard(
      text,
      false,
      !deps.systemActionKeyboardOpen.value && canRestoreSystemInputFocus()
    )
  }

  return {
    getSendFn,
    getActiveTerminalRef,
    canRestoreSystemInputFocus,
    focusSystemInput,
    pasteActiveTerminal,
    adjustActiveTerminalFontSize,
    registerTermRef,
  }
}
