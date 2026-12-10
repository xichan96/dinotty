// Visual configuration for the xterm instance.
//
// Kept out of `useTerminal` so the theme/font mapping is a pure function of
// the effective text settings and the CSS custom properties, testable without
// a DOM terminal. Behaviour is unchanged from the inline object it replaced.
import { isTauri } from '../app/useTransport'
import { hostTarget } from '../../utils/clientPlatform'

export interface TerminalTextSettings {
  font_family: string
  font_size: number
  line_height: number
  letter_spacing: number
  scrollback: number
  cursor_blink: boolean
  cursor_style: string
}

export interface TerminalAppearance {
  cursorBlink: boolean
  cursorStyle: string
  scrollback: number
  fontSize: number
  fontFamily: string
  lineHeight: number
  letterSpacing: number
  theme: Record<string, string>
}

/** Configured family wins; blank falls back to the host's monospace choice. */
export function resolveTerminalFontFamily(configuredFamily: string, cssFallback: string): string {
  if (configuredFamily) return configuredFamily
  if (isTauri() && hostTarget()?.startsWith('linux-')) return 'monospace'
  return cssFallback
}

/** Map the app's CSS custom properties onto xterm's 16-colour theme. */
export function buildTerminalTheme(cssVar: (name: string) => string): Record<string, string> {
  const v = (name: string) => cssVar(name) || ''
  return {
    background: v('--bg') || '#1A1A1A',
    foreground: v('--fg') || '#C7C7C7',
    cursor: v('--fg-muted') || '#666666',
    cursorAccent: v('--color-black') || '#000000',
    selectionBackground: 'rgba(77,127,255,0.35)',
    black: v('--color-black') || '#000000',
    red: v('--color-red') || '#C91B00',
    green: v('--color-green') || '#00C200',
    yellow: v('--color-yellow') || '#C7C400',
    blue: v('--color-blue') || '#0225C7',
    magenta: v('--color-magenta') || '#CA30C7',
    cyan: v('--color-cyan') || '#00C5C7',
    white: v('--color-white') || '#C7C7C7',
    brightBlack: v('--color-bright-black') || '#686868',
    brightRed: v('--color-bright-red') || '#FF6E67',
    brightGreen: v('--color-bright-green') || '#5FFA68',
    brightYellow: v('--color-bright-yellow') || '#FFFC67',
    brightBlue: v('--color-bright-blue') || '#6871FF',
    brightMagenta: v('--color-bright-magenta') || '#FF77FF',
    brightCyan: v('--color-bright-cyan') || '#60FDFF',
    brightWhite: v('--color-bright-white') || '#FFFFFF',
  }
}

export function buildTerminalAppearance(
  text: TerminalTextSettings,
  cssVar: (name: string) => string
): TerminalAppearance {
  return {
    cursorBlink: text.cursor_blink,
    cursorStyle: text.cursor_style,
    scrollback: text.scrollback,
    fontSize: text.font_size,
    fontFamily: resolveTerminalFontFamily(text.font_family, cssVar('--font-mono')),
    lineHeight: text.line_height,
    letterSpacing: text.letter_spacing,
    theme: buildTerminalTheme(cssVar),
  }
}
