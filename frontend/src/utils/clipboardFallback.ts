// Clipboard read chain for the terminal paste action: Tauri plugin first,
// then the browser API, then the Dinotty host endpoint (for Linux browsers
// where readText is unavailable or denied).
import { readText as readTauriClipboard } from '@tauri-apps/plugin-clipboard-manager'
import { isTauri } from '../composables/app/useTransport'
import { readHostClipboard } from './clipboard'

export type ClipboardSource = 'tauri' | 'browser' | 'host'

export interface ClipboardRead {
  text: string | null
  source: ClipboardSource | null
}

export async function readClipboardWithFallback(): Promise<ClipboardRead> {
  if (isTauri()) {
    try {
      return { text: await readTauriClipboard(), source: 'tauri' }
    } catch (err) {
      console.warn('[TerminalPane] Tauri clipboard read failed:', err)
    }
  }

  if (typeof navigator !== 'undefined' && navigator.clipboard?.readText) {
    try {
      return { text: await navigator.clipboard.readText(), source: 'browser' }
    } catch (err) {
      console.warn('[TerminalPane] Browser clipboard read failed:', err)
    }
  }

  const host = await readHostClipboard()
  if (host !== null) return { text: host, source: 'host' }
  return { text: null, source: null }
}
