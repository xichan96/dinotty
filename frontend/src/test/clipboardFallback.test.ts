import { beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  isTauri: vi.fn(),
  readClipboardText: vi.fn(),
  readHostClipboard: vi.fn(),
}))

vi.mock('../composables/app/useTransport', () => ({ isTauri: mocks.isTauri }))
vi.mock('../utils/clipboard', () => ({
  readHostClipboard: mocks.readHostClipboard,
}))
vi.mock('@tauri-apps/plugin-clipboard-manager', () => ({
  readText: mocks.readClipboardText,
}))

import { readClipboardWithFallback } from '../utils/clipboardFallback'

describe('readClipboardWithFallback', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.isTauri.mockReturnValue(false)
    mocks.readHostClipboard.mockResolvedValue(null)
    Object.defineProperty(navigator, 'clipboard', {
      value: { readText: vi.fn().mockResolvedValue('browser text') },
      configurable: true,
    })
  })

  it('uses the Tauri clipboard when available', async () => {
    mocks.isTauri.mockReturnValue(true)
    mocks.readClipboardText.mockResolvedValue('tauri text')
    await expect(readClipboardWithFallback()).resolves.toEqual({
      text: 'tauri text',
      source: 'tauri',
    })
  })

  it('falls back to the browser API', async () => {
    await expect(readClipboardWithFallback()).resolves.toEqual({
      text: 'browser text',
      source: 'browser',
    })
  })

  it('falls back to the host clipboard when the browser denies', async () => {
    Object.defineProperty(navigator, 'clipboard', {
      value: { readText: vi.fn().mockRejectedValue(new Error('denied')) },
      configurable: true,
    })
    mocks.readHostClipboard.mockResolvedValue('host text')
    await expect(readClipboardWithFallback()).resolves.toEqual({
      text: 'host text',
      source: 'host',
    })
  })

  it('reports null when every source fails', async () => {
    Object.defineProperty(navigator, 'clipboard', { value: undefined, configurable: true })
    await expect(readClipboardWithFallback()).resolves.toEqual({ text: null, source: null })
  })
})
