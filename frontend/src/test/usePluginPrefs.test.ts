import { beforeEach, describe, expect, it, vi } from 'vitest'
import { reactive } from 'vue'

const mocks = vi.hoisted(() => ({
  saveSettings: vi.fn(),
  setUserVisible: vi.fn(),
}))

const state = vi.hoisted(() => ({
  plugin_prefs: undefined as any,
}))

vi.mock('../composables/settings/useSettings', () => ({
  useSettings: () => ({ settings: state, saveSettings: mocks.saveSettings }),
}))

vi.mock('../stores/pluginOverlays', () => ({
  usePluginOverlaysStore: () => ({ setUserVisible: mocks.setUserVisible }),
}))

import { FLOAT_OPACITY_MAX, FLOAT_OPACITY_MIN, usePluginPrefs } from '../composables/plugin/usePluginPrefs'

describe('usePluginPrefs', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    state.plugin_prefs = { hidden_toolbar: [], hidden_overlays: [], show_incompatible: false }
  })

  it('toggles toolbar visibility and persists', async () => {
    const prefs = usePluginPrefs()
    expect(prefs.hiddenToolbarIncludes('p')).toBe(false)

    await prefs.toggleToolbarVisible('p', false)
    expect(state.plugin_prefs.hidden_toolbar).toEqual(['p'])
    expect(prefs.hiddenToolbarIncludes('p')).toBe(true)

    await prefs.toggleToolbarVisible('p', true)
    expect(state.plugin_prefs.hidden_toolbar).toEqual([])
    expect(mocks.saveSettings).toHaveBeenCalledTimes(2)
  })

  it('defaults the open mode to tab and stores valid modes', () => {
    const prefs = usePluginPrefs()
    expect(prefs.openModeOf('p')).toBe('tab')

    prefs.onOpenModeChange('p', 'floating')
    expect(state.plugin_prefs.open_modes.p).toBe('floating')
    expect(mocks.saveSettings).toHaveBeenCalled()

    prefs.onOpenModeChange('p', 'nonsense')
    expect(state.plugin_prefs.open_modes.p).toBe('tab')
  })

  it('clamps float opacity and reports a percentage', () => {
    state.plugin_prefs.float_opacity = { a: 0.1, b: 0.5, c: 2 }
    const prefs = usePluginPrefs()
    expect(prefs.floatOpacityOf('a')).toBe(FLOAT_OPACITY_MIN)
    expect(prefs.floatOpacityOf('b')).toBe(0.5)
    expect(prefs.floatOpacityOf('c')).toBe(FLOAT_OPACITY_MAX)
    expect(prefs.floatOpacityOf('missing')).toBe(FLOAT_OPACITY_MAX)
    expect(prefs.floatOpacityPercent('b')).toBe(50)
  })

  it('updates opacity live and commits on change', () => {
    const prefs = usePluginPrefs()
    prefs.onFloatOpacityInput('p', '0.7')
    expect(state.plugin_prefs.float_opacity.p).toBe(0.7)
    expect(mocks.saveSettings).not.toHaveBeenCalled()

    prefs.onFloatOpacityInput('p', '5')
    expect(state.plugin_prefs.float_opacity.p).toBe(FLOAT_OPACITY_MAX)

    prefs.onFloatOpacityInput('p', 'nope')
    expect(state.plugin_prefs.float_opacity.p).toBe(FLOAT_OPACITY_MAX)

    prefs.onFloatOpacityCommit()
    expect(mocks.saveSettings).toHaveBeenCalledTimes(1)
  })

  it('names overlays and toggles them through the store', () => {
    const prefs = usePluginPrefs()
    expect(prefs.overlayName('overlay-demo:fab')).toBe('Fab')
    expect(prefs.hiddenOverlayIncludes('overlay-demo:fab')).toBe(false)

    prefs.onToggleOverlay('overlay-demo:fab', false)
    expect(mocks.setUserVisible).toHaveBeenCalledWith('overlay-demo:fab', false)
    expect(mocks.saveSettings).toHaveBeenCalled()
  })
})
