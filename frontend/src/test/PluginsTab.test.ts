// @vitest-environment jsdom
import { mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent } from 'vue'
import PluginsTab from '../components/settings/PluginsTab.vue'
import { usePluginOverlaysStore } from '../stores/pluginOverlays'
import { settings } from '../composables/settings/useSettings'

const transportMocks = vi.hoisted(() => ({
  isTauri: vi.fn(),
  tauriInvoke: vi.fn(),
}))

const pluginMocks = vi.hoisted(() => ({
  fetchMarket: vi.fn(),
  fetchReadme: vi.fn(),
  installFromMarket: vi.fn(),
  loadAll: vi.fn(),
  unloadPlugin: vi.fn(),
  loadedPlugins: new Map<string, any>(),
}))

vi.mock('../composables/shared/apiBase', () => ({
  authFetch: vi.fn().mockResolvedValue(new Response(null, { status: 200 })),
  apiUrl: (path: string) => path,
  getApiBase: vi.fn().mockResolvedValue(''),
}))

vi.mock('../composables/app/useTransport', () => ({
  isTauri: transportMocks.isTauri,
  tauriInvoke: transportMocks.tauriInvoke,
}))

vi.mock('../composables/plugin/usePluginLoader', () => ({
  usePluginLoader: () => ({
    loadedPlugins: pluginMocks.loadedPlugins,
    loadAll: pluginMocks.loadAll,
    unloadPlugin: pluginMocks.unloadPlugin,
  }),
}))

vi.mock('../composables/plugin/useMarketplace', async () => {
  const { ref } = await import('vue')
  return {
    useMarketplace: () => ({
      plugins: ref([]),
      loading: ref(false),
      error: ref(''),
      installing: ref(new Set<string>()),
      fetchMarket: pluginMocks.fetchMarket,
      fetchReadme: pluginMocks.fetchReadme,
      installFromMarket: pluginMocks.installFromMarket,
    }),
  }
})

describe('PluginsTab folder picker', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    setActivePinia(createPinia())
    pluginMocks.loadedPlugins.clear()
    settings.plugin_prefs = { hidden_toolbar: [], hidden_overlays: [], show_incompatible: false }
    transportMocks.isTauri.mockReturnValue(true)
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('uses the native system picker when installing a plugin folder in Tauri', async () => {
    transportMocks.tauriInvoke.mockResolvedValue('C:\\plugins\\sample')
    const wrapper = mount(PluginsTab, {
      global: { stubs: { ConfirmModal: true } },
    })

    await wrapper.findAll('.plugin-tab')[1].trigger('click')
    await wrapper.find('.plugin-toolbar .plugin-action-btn').trigger('click')
    await wrapper.get('.plugin-browse-btn').trigger('click')

    expect(transportMocks.tauriInvoke).toHaveBeenCalledWith('pick_workspace_dir', {
      base: undefined,
    })
    expect(wrapper.get('.plugin-browse-btn').text()).toBe('C:\\plugins\\sample')
    expect(wrapper.findComponent({ name: 'FilePickerModal' }).exists()).toBe(false)
    wrapper.unmount()
  })

  it('shows a per-overlay toggle in the installed tab and persists hiding via the pref', async () => {
    const store = usePluginOverlaysStore()
    store.register('overlay-demo', [
      { id: 'overlay-demo:fab', component: defineComponent({ render: () => null }) },
    ])
    pluginMocks.loadedPlugins.set('overlay-demo', {
      id: 'overlay-demo',
      manifest: { name: 'Overlay Demo', version: '0.1.0', description: 'demo', permissions: [] },
      state: 'active',
      exports: {},
      isDevLink: false,
    })

    const wrapper = mount(PluginsTab, {
      global: { stubs: { ConfirmModal: true } },
    })

    await wrapper.findAll('.plugin-tab')[1].trigger('click')
    await wrapper.get('[data-plugin-id="overlay-demo"]').trigger('click')

    const toggle = wrapper.get('.plugin-toggle-inline[title="overlay-demo:fab"]')
    expect(toggle.text()).toContain('Fab')
    const input = toggle.get('input[type="checkbox"]')
    expect((input.element as HTMLInputElement).checked).toBe(true)

    await input.setValue(false)

    expect(store.isVisible(store.overlays[0] as Parameters<typeof store.isVisible>[0])).toBe(false)
    expect(settings.plugin_prefs.hidden_overlays).toContain('overlay-demo:fab')
    expect((input.element as HTMLInputElement).checked).toBe(false)
    wrapper.unmount()
  })

  function seedComponentPlugin(id: string, name: string) {
    pluginMocks.loadedPlugins.set(id, {
      id,
      manifest: { name, version: '1.0.0', description: 'd', permissions: [] },
      state: 'active',
      exports: { component: defineComponent({ render: () => null }) },
      isDevLink: false,
    })
  }

  async function mountInstalled(selectId?: string) {
    const wrapper = mount(PluginsTab, {
      global: { stubs: { ConfirmModal: true } },
    })
    await wrapper.findAll('.plugin-tab')[1].trigger('click')
    if (selectId) await wrapper.get(`[data-plugin-id="${selectId}"]`).trigger('click')
    return wrapper
  }

  it('hides the open-mode selector for plugins without a component', async () => {
    pluginMocks.loadedPlugins.set('overlay-demo', {
      id: 'overlay-demo',
      manifest: { name: 'Overlay Demo', version: '0.1.0', description: 'demo', permissions: [] },
      state: 'active',
      exports: {},
      isDevLink: false,
    })
    const wrapper = await mountInstalled('overlay-demo')
    expect(wrapper.find('.plugin-open-mode-select').exists()).toBe(false)
    wrapper.unmount()
  })

  it('persists a floating open mode to the pref on change', async () => {
    seedComponentPlugin('json-formatter', 'JSON Formatter')
    const wrapper = await mountInstalled('json-formatter')
    const select = wrapper.get('.plugin-open-mode-select')
    await select.setValue('floating')
    expect(settings.plugin_prefs?.open_modes?.['json-formatter']).toBe('floating')

    await select.setValue('tab')
    expect(settings.plugin_prefs?.open_modes?.['json-formatter']).toBe('tab')
    wrapper.unmount()
  })

  it('offers a pane option in the open-mode select', async () => {
    seedComponentPlugin('json-formatter', 'JSON Formatter')
    const wrapper = await mountInstalled('json-formatter')
    const paneOption = wrapper
      .get('.plugin-open-mode-select')
      .findAll('option')
      .find((o) => o.attributes('value') === 'pane')
    expect(paneOption).toBeTruthy()
    wrapper.unmount()
  })

  it('persists a pane open mode to the pref on change', async () => {
    seedComponentPlugin('json-formatter', 'JSON Formatter')
    const wrapper = await mountInstalled('json-formatter')
    const select = wrapper.get('.plugin-open-mode-select')
    await select.setValue('pane')
    expect(settings.plugin_prefs?.open_modes?.['json-formatter']).toBe('pane')

    await select.setValue('floating')
    expect(settings.plugin_prefs?.open_modes?.['json-formatter']).toBe('floating')
    wrapper.unmount()
  })

  it('reflects a pre-seeded pane pref on mount', async () => {
    seedComponentPlugin('json-formatter', 'JSON Formatter')
    settings.plugin_prefs = {
      hidden_toolbar: [],
      hidden_overlays: [],
      show_incompatible: false,
      open_modes: { 'json-formatter': 'pane' },
    }
    const wrapper = await mountInstalled('json-formatter')
    const select = wrapper.get('.plugin-open-mode-select')
    expect((select.element as HTMLSelectElement).value).toBe('pane')
    wrapper.unmount()
  })

  it('reflects a pre-seeded floating pref on mount', async () => {
    seedComponentPlugin('json-formatter', 'JSON Formatter')
    settings.plugin_prefs = {
      hidden_toolbar: [],
      hidden_overlays: [],
      show_incompatible: false,
      open_modes: { 'json-formatter': 'floating' },
    }
    const wrapper = await mountInstalled('json-formatter')
    const select = wrapper.get('.plugin-open-mode-select')
    expect((select.element as HTMLSelectElement).value).toBe('floating')
    wrapper.unmount()
  })

  it('reveals and persists a floating-window opacity slider when open mode is floating', async () => {
    seedComponentPlugin('json-formatter', 'JSON Formatter')
    const wrapper = await mountInstalled('json-formatter')

    // Default open mode (tab): the opacity slider stays hidden.
    expect(wrapper.find('.plugin-float-opacity-row').exists()).toBe(false)

    const select = wrapper.get('.plugin-open-mode-select')
    await select.setValue('floating')
    const row = wrapper.get('.plugin-float-opacity-row')
    const range = row.get('input[type="range"]')
    expect((range.element as HTMLInputElement).value).toBe('1')

    await range.setValue('0.6')
    await range.trigger('change')
    expect(settings.plugin_prefs?.float_opacity?.['json-formatter']).toBeCloseTo(0.6)
    expect(row.text()).toContain('60%')

    // Switching away from floating hides the slider but keeps the stored value.
    await select.setValue('tab')
    expect(wrapper.find('.plugin-float-opacity-row').exists()).toBe(false)
    expect(settings.plugin_prefs?.float_opacity?.['json-formatter']).toBeCloseTo(0.6)
    wrapper.unmount()
  })

  it('shows preferences in the detail for component plugins', async () => {
    seedComponentPlugin('json-formatter', 'JSON Formatter')
    const wrapper = await mountInstalled('json-formatter')

    const panel = wrapper.get('.plugin-prefs-panel')
    expect(panel.find('.plugin-open-mode-select').exists()).toBe(true)
    expect(panel.find('input[type="checkbox"]').exists()).toBe(true)
    wrapper.unmount()
  })

  it('renders a known manifest icon and falls back to the plugin initial', async () => {
    pluginMocks.loadedPlugins.set('json-formatter', {
      id: 'json-formatter',
      manifest: {
        name: 'JSON Formatter',
        version: '1.0.0',
        description: 'd',
        icon: 'braces',
        permissions: [],
      },
      state: 'active',
      exports: { component: defineComponent({ render: () => null }) },
      isDevLink: false,
    })
    pluginMocks.loadedPlugins.set('overlay-demo', {
      id: 'overlay-demo',
      manifest: {
        name: 'Overlay Demo',
        version: '0.1.0',
        description: 'd',
        icon: 'not-a-real-icon',
        permissions: [],
      },
      state: 'active',
      exports: {},
      isDevLink: false,
    })

    const wrapper = await mountInstalled('json-formatter')
    expect(wrapper.find('.plugin-list-icon svg').exists()).toBe(true)
    expect(wrapper.find('.plugin-detail-icon svg').exists()).toBe(true)

    await wrapper.get('[data-plugin-id="overlay-demo"]').trigger('click')
    expect(wrapper.get('[data-plugin-id="overlay-demo"] .plugin-list-icon').text()).toBe('O')
    expect(wrapper.get('.plugin-detail-icon').text()).toBe('O')
    expect(wrapper.find('.plugin-detail-icon svg').exists()).toBe(false)
    wrapper.unmount()
  })
})
