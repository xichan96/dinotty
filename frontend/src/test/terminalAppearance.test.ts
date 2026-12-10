import { beforeEach, describe, expect, it, vi } from 'vitest'

const platform = vi.hoisted(() => ({
  isTauri: vi.fn(),
  hostTarget: vi.fn(),
}))

vi.mock('../composables/app/useTransport', () => ({ isTauri: platform.isTauri }))
vi.mock('../utils/clientPlatform', () => ({ hostTarget: platform.hostTarget }))

import {
  buildTerminalAppearance,
  buildTerminalTheme,
  resolveTerminalFontFamily,
  type TerminalTextSettings,
} from '../composables/terminal/terminalAppearance'

const text: TerminalTextSettings = {
  font_family: '',
  font_size: 14,
  line_height: 1.2,
  letter_spacing: 1,
  scrollback: 5000,
  cursor_blink: true,
  cursor_style: 'bar',
}

const cssVars: Record<string, string> = {
  '--font-mono': 'JetBrains Mono',
  '--bg': '#101010',
  '--fg': '#eeeeee',
  '--color-red': '#ff0000',
  '--color-bright-cyan': '#00ffff',
}

const cssVar = (name: string) => cssVars[name] ?? ''

describe('terminalAppearance', () => {
  beforeEach(() => {
    platform.isTauri.mockReturnValue(false)
    platform.hostTarget.mockReturnValue(undefined)
  })

  it('maps CSS variables into the xterm theme and fills missing colours', () => {
    const theme = buildTerminalTheme(cssVar)
    expect(theme.background).toBe('#101010')
    expect(theme.foreground).toBe('#eeeeee')
    expect(theme.red).toBe('#ff0000')
    expect(theme.brightCyan).toBe('#00ffff')
    // Not provided by the fake stylesheet: historical defaults stay.
    expect(theme.green).toBe('#00C200')
    expect(theme.selectionBackground).toBe('rgba(77,127,255,0.35)')
  })

  it('carries the effective text settings into the terminal options', () => {
    const appearance = buildTerminalAppearance(text, cssVar)
    expect(appearance).toMatchObject({
      cursorBlink: true,
      cursorStyle: 'bar',
      scrollback: 5000,
      fontSize: 14,
      fontFamily: 'JetBrains Mono',
      lineHeight: 1.2,
      letterSpacing: 1,
    })
    expect(appearance.theme.background).toBe('#101010')
  })

  it('prefers a configured font family over the CSS fallback', () => {
    expect(resolveTerminalFontFamily('Fira Code', 'JetBrains Mono')).toBe('Fira Code')
    expect(resolveTerminalFontFamily('', 'JetBrains Mono')).toBe('JetBrains Mono')
  })

  it('uses plain monospace for Linux Tauri hosts without a configured family', () => {
    platform.isTauri.mockReturnValue(true)
    platform.hostTarget.mockReturnValue('linux-x86_64')
    expect(resolveTerminalFontFamily('', 'JetBrains Mono')).toBe('monospace')
    expect(resolveTerminalFontFamily('Fira Code', 'JetBrains Mono')).toBe('Fira Code')
  })
})
