import { beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  touch: vi.fn(),
  guard: vi.fn(),
}))
const settingsState = vi.hoisted(() => ({
  mobile_input_mode: 'builtin' as string,
  keyboard_guard_mode: 'auto' as string,
}))

vi.mock('../composables/settings/useSettings', () => ({ settings: settingsState }))
vi.mock('../utils/terminalInput', () => ({ isTouchDevice: mocks.touch }))
vi.mock('../utils/keyboardGuardMode', () => ({ hasOpenGuard: mocks.guard }))

import {
  configureAllMobileInputTextareas,
  configureMobileInputTextarea,
  getActivePaneId,
  hasRecentTrustedActivity,
  installTrustedActivityTracker,
  isKbTypingLocked,
  setActivePaneId,
  setKbTypingLock,
  setSystemImeAuthorized,
} from '../composables/terminal/terminalFocus'

function textarea(): HTMLTextAreaElement {
  const el = document.createElement('textarea')
  el.className = 'xterm-helper-textarea'
  document.body.appendChild(el)
  return el
}

describe('terminalFocus', () => {
  beforeEach(() => {
    vi.useRealTimers()
    document.body.innerHTML = ''
    settingsState.mobile_input_mode = 'builtin'
    settingsState.keyboard_guard_mode = 'auto'
    mocks.touch.mockReturnValue(false)
    mocks.guard.mockReturnValue(false)
    setKbTypingLock(false)
    setSystemImeAuthorized(false)
  })

  it('tracks the active pane', () => {
    setActivePaneId('pane-a')
    expect(getActivePaneId()).toBe('pane-a')
    setActivePaneId(null)
    expect(getActivePaneId()).toBeNull()
  })

  it('disables every helper textarea under the typing lock', () => {
    const first = textarea()
    const second = textarea()
    expect(isKbTypingLocked()).toBe(false)

    setKbTypingLock(true)
    expect(isKbTypingLocked()).toBe(true)
    expect(first.disabled).toBe(true)
    expect(second.disabled).toBe(true)

    setKbTypingLock(false)
    expect(first.disabled).toBe(false)
  })

  it('configures the software keyboard for builtin and system modes', () => {
    const el = textarea()
    configureMobileInputTextarea(el, 'builtin')
    expect(el.inputMode).toBe('none')
    expect(el.getAttribute('virtualkeyboardpolicy')).toBe('manual')

    mocks.touch.mockReturnValue(false)
    configureMobileInputTextarea(el, 'system')
    expect(el.inputMode).toBe('text')
    expect(el.getAttribute('virtualkeyboardpolicy')).toBe('auto')
    expect(el.enterKeyHint).toBe('enter')
  })

  it('keeps system IME manual on guarded touch devices until authorized', () => {
    const el = textarea()
    mocks.touch.mockReturnValue(true)
    mocks.guard.mockReturnValue(true)

    configureMobileInputTextarea(el, 'system')
    expect(el.inputMode).toBe('none')

    setSystemImeAuthorized(true)
    configureMobileInputTextarea(el, 'system')
    expect(el.inputMode).toBe('text')
  })

  it('applies a configuration to all helper textareas', () => {
    const first = textarea()
    const second = textarea()
    mocks.touch.mockReturnValue(false)
    configureAllMobileInputTextareas('system')
    expect(first.inputMode).toBe('text')
    expect(second.inputMode).toBe('text')
  })

  it('records trusted gestures for the claim window', () => {
    vi.useFakeTimers()
    vi.setSystemTime(10_000)
    installTrustedActivityTracker()
    const event = new Event('pointerdown')
    Object.defineProperty(event, 'isTrusted', { value: true })
    document.dispatchEvent(event)

    expect(hasRecentTrustedActivity()).toBe(true)
    vi.setSystemTime(12_000)
    expect(hasRecentTrustedActivity()).toBe(false)
  })
})
