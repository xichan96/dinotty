// Module-level focus/input state shared by terminal instances: which pane may
// send input, the trusted-gesture window used to claim PTY ownership, and the
// mobile textarea configuration (sticky typing lock / system IME authorization).
// Moved out of useTerminal; useTerminal re-exports the public surface.
import { settings, type MobileInputMode } from '../settings/useSettings'
import { hasOpenGuard } from '../../utils/keyboardGuardMode'
import { isTouchDevice } from '../../utils/terminalInput'

// Guard for Tauri WKWebView multi-focus: only the active pane should send input.
let activePane: string | null = null

export function setActivePaneId(paneId: string | null) {
  activePane = paneId
}

export function getActivePaneId(): string | null {
  return activePane
}

// Last trusted local gesture. Programmatic focus calls must not claim PTY
// ownership; only a local user action should.
let lastTrustedActivityAt = 0
let activityTrackerInstalled = false
export const CLAIM_ACTIVITY_WINDOW_MS = 1500

export function installTrustedActivityTracker() {
  if (activityTrackerInstalled || typeof document === 'undefined') return
  activityTrackerInstalled = true
  const mark = (event: Event) => {
    if (event.isTrusted) lastTrustedActivityAt = Date.now()
  }
  document.addEventListener('pointerdown', mark, true)
  document.addEventListener('keydown', mark, true)
  document.addEventListener('touchstart', mark, true)
}

export function hasRecentTrustedActivity(windowMs = CLAIM_ACTIVITY_WINDOW_MS): boolean {
  return Date.now() - lastTrustedActivityAt <= windowMs
}

// Sticky typing mode (mobile web): while the user types in the app's own
// textarea, every xterm helper textarea is disabled so focus can never leave
// the app input (which would close the iOS system keyboard).
let kbTypingLock = false
let systemImeAuthorized = false

export function setSystemImeAuthorized(open: boolean) {
  systemImeAuthorized = open
}

export function setKbTypingLock(active: boolean) {
  kbTypingLock = active
  document.querySelectorAll('.xterm-helper-textarea').forEach((el) => {
    ;(el as HTMLTextAreaElement).disabled = active
  })
}

export function isKbTypingLocked(): boolean {
  return kbTypingLock
}

export function configureMobileInputTextarea(
  textarea: HTMLTextAreaElement,
  mode: MobileInputMode | null | undefined = settings.mobile_input_mode
) {
  const allowSoftwareKeyboard =
    mode === 'system' &&
    (!isTouchDevice() || !hasOpenGuard(settings.keyboard_guard_mode) || systemImeAuthorized)
  if (allowSoftwareKeyboard) {
    textarea.inputMode = 'text'
    textarea.setAttribute('virtualkeyboardpolicy', 'auto')
    textarea.enterKeyHint = 'enter'
  } else {
    textarea.inputMode = 'none'
    textarea.setAttribute('virtualkeyboardpolicy', 'manual')
    textarea.removeAttribute('enterkeyhint')
  }
  textarea.disabled = kbTypingLock
}

export function configureAllMobileInputTextareas(mode: MobileInputMode | null | undefined) {
  if (typeof document === 'undefined') return
  document.querySelectorAll<HTMLTextAreaElement>('.xterm-helper-textarea').forEach((textarea) => {
    configureMobileInputTextarea(textarea, mode)
  })
}
