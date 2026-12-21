import { beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  imageOptions: undefined as Record<string, unknown> | undefined,
  loaded: [] as { kind: string }[],
  events: [] as string[],
  webglDisabled: false,
}))

vi.mock('@xterm/addon-unicode11', () => ({
  Unicode11Addon: class {
    kind = 'unicode11'
  },
}))
vi.mock('@xterm/addon-webgl', () => ({
  WebglAddon: class {
    kind = 'webgl'
    onContextLoss() {}
    dispose() {}
  },
}))
vi.mock('@xterm/addon-image', () => ({
  ImageAddon: class {
    kind = 'image'
    constructor(options: Record<string, unknown>) {
      mocks.imageOptions = options
    }
  },
}))
vi.mock('@xterm/addon-search', () => ({
  SearchAddon: class {
    kind = 'search'
  },
}))
vi.mock('../composables/debug/useDebugRecorder', () => ({
  isWebglDisabled: () => mocks.webglDisabled,
  recordEvent: (name: string) => mocks.events.push(name),
}))
vi.mock('../utils/clipboard', () => ({ copyToClipboard: vi.fn() }))

import { installTerminalAddons } from '../composables/terminal/terminalAddons'

function makeXterm() {
  return {
    unicode: { activeVersion: '' },
    loadAddon: vi.fn((addon: { kind: string }) => {
      mocks.loaded.push(addon)
    }),
  } as unknown as Parameters<typeof installTerminalAddons>[0]
}

beforeEach(() => {
  mocks.imageOptions = undefined
  mocks.loaded = []
  mocks.events = []
  mocks.webglDisabled = false
})

describe('installTerminalAddons inline images', () => {
  it('loads ImageAddon after WebGL with IIP on, sixel off and size reports on', () => {
    const xterm = makeXterm()
    const { searchAddon } = installTerminalAddons(xterm)

    expect(mocks.loaded.map((addon) => addon.kind)).toEqual([
      'unicode11',
      'webgl',
      'image',
      'search',
    ])
    expect(searchAddon).toBe(mocks.loaded[3])
    expect(mocks.imageOptions).toEqual({
      iipSupport: true,
      sixelSupport: false,
      enableSizeReports: true,
    })
    expect(mocks.events).toContain('gl-ok')
  })

  it('still loads ImageAddon when WebGL is disabled', () => {
    mocks.webglDisabled = true
    const xterm = makeXterm()
    installTerminalAddons(xterm)

    expect(mocks.loaded.map((addon) => addon.kind)).toEqual(['unicode11', 'image', 'search'])
    expect(mocks.imageOptions).toEqual({
      iipSupport: true,
      sixelSupport: false,
      enableSizeReports: true,
    })
  })
})
