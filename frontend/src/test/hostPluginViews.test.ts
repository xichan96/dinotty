import { describe, expect, it } from 'vitest'
import { HOST_PLUGIN_VIEWS, hasHostPluginView } from '../utils/hostPluginViews'
import { PLUGIN_MARKET_ID } from '../utils/systemPluginIds'
import BuiltinKeyboardInfo from '../components/settings/BuiltinKeyboardInfo.vue'

describe('host plugin view registry', () => {
  it('maps builtin-keyboard to its info card view', () => {
    expect(HOST_PLUGIN_VIEWS['builtin-keyboard']).toBe(BuiltinKeyboardInfo)
  })

  it('registers the plugin market as a host-owned page', () => {
    expect(HOST_PLUGIN_VIEWS[PLUGIN_MARKET_ID]).toBeTruthy()
    expect(hasHostPluginView(PLUGIN_MARKET_ID)).toBe(true)
  })

  it('reports registered ids and rejects unknown plugin ids', () => {
    expect(hasHostPluginView('builtin-keyboard')).toBe(true)
    expect(hasHostPluginView('mini-keyboard')).toBe(false)
  })
})
