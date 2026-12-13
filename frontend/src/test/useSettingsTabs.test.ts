import { mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, ref } from 'vue'
import { useSettingsTabs } from '../composables/settings/useSettingsTabs'
import { useUiStore } from '../stores/uiStore'

const ids = ['general', 'appearance', 'keyboard', 'monitor', 'notification', 'advanced', 'about']

function host(onOpenAbout = vi.fn()) {
  const Host = defineComponent({
    setup() {
      const api = useSettingsTabs({
        open: ref(true),
        tabIds: () => ids,
        onOpenAbout,
      })
      return { ...api, onOpenAbout }
    },
    template: '<div ref="tabsRef"></div>',
  })
  const wrapper = mount(Host)
  return { wrapper, api: wrapper.vm as any, onOpenAbout }
}

function key(k: 'ArrowLeft' | 'ArrowRight') {
  const event = new KeyboardEvent('keydown', { key: k })
  return { event, preventDefault: vi.spyOn(event, 'preventDefault') }
}

describe('useSettingsTabs', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
  })

  it('starts on the general tab', () => {
    const { api } = host()
    expect(api.activeTab).toBe('general')
  })

  it('moves right and wraps, preventing the browser default', async () => {
    const { api } = host()
    const right = key('ArrowRight')
    api.onTabKeydown(right.event)
    expect(right.preventDefault).toHaveBeenCalled()
    expect(api.activeTab).toBe('appearance')

    api.activeTab = 'about'
    api.onTabKeydown(key('ArrowRight').event)
    expect(api.activeTab).toBe('general')
  })

  it('moves left and wraps', () => {
    const { api } = host()
    api.activeTab = 'general'
    api.onTabKeydown(key('ArrowLeft').event)
    expect(api.activeTab).toBe('about')
  })

  it('ignores non-arrow keys', () => {
    const { api } = host()
    const event = new KeyboardEvent('keydown', { key: 'Tab' })
    const prevent = vi.spyOn(event, 'preventDefault')
    api.onTabKeydown(event)
    expect(api.activeTab).toBe('general')
    expect(prevent).not.toHaveBeenCalled()
  })

  it('jumps to the keyboard tab and opens settings on the plugin event', () => {
    const { api } = host()
    window.dispatchEvent(new Event('dinotty:open-settings-keyboard'))
    expect(api.activeTab).toBe('keyboard')
    expect(useUiStore().settingsOpen).toBe(true)
  })

  it('opens the about tab through the callback', () => {
    const onOpenAbout = vi.fn()
    const { api } = host(onOpenAbout)
    api.openAbout()
    expect(api.activeTab).toBe('about')
    expect(onOpenAbout).toHaveBeenCalledTimes(1)
  })

  it('reports overflow until the strip is scrolled to its end', () => {
    const { api, wrapper } = host()
    const el = wrapper.element as HTMLElement
    Object.defineProperties(el, {
      scrollWidth: { value: 300, configurable: true },
      clientWidth: { value: 100, configurable: true },
      scrollLeft: { value: 0, configurable: true, writable: true },
    })
    api.updateTabsOverflow()
    expect(api.tabsOverflow).toBe(true)

    el.scrollLeft = 200
    api.updateTabsOverflow()
    expect(api.tabsOverflow).toBe(false)
  })
})
