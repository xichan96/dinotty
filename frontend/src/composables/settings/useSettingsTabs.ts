// Tab selection, keyboard roving and overflow state for the settings panel.
// Kept out of the component so the arrow-key/focus behaviour is testable
// without mounting the whole panel.
import { nextTick, onBeforeUnmount, onMounted, ref, watch, type Ref } from 'vue'
import { useUiStore } from '../../stores/uiStore'

export type SettingsTabId =
  'general' | 'appearance' | 'keyboard' | 'monitor' | 'notification' | 'advanced' | 'about'

export interface SettingsTabsOptions {
  open: Ref<boolean>
  tabIds: () => string[]
  onOpenAbout: () => void
}

export function useSettingsTabs(options: SettingsTabsOptions) {
  const ui = useUiStore()
  const activeTab = ref<SettingsTabId>('general')
  const tabsRef = ref<HTMLElement | null>(null)
  const tabsOverflow = ref(false)

  function updateTabsOverflow() {
    const el = tabsRef.value
    if (!el) return
    tabsOverflow.value =
      el.scrollWidth > el.clientWidth && el.scrollLeft + el.clientWidth < el.scrollWidth
  }

  function onTabKeydown(e: KeyboardEvent) {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return
    e.preventDefault()
    const ids = options.tabIds()
    if (ids.length === 0) return
    const idx = ids.indexOf(activeTab.value)
    const next =
      e.key === 'ArrowRight' ? (idx + 1) % ids.length : (idx - 1 + ids.length) % ids.length
    activeTab.value = ids[next] as SettingsTabId
    nextTick(() => {
      document.getElementById(`settings-tab-${ids[next]}`)?.focus()
      updateTabsOverflow()
    })
  }

  function openAbout() {
    activeTab.value = 'about'
    options.onOpenAbout()
  }

  // Plugin pages (e.g. the builtin-keyboard info card) can jump straight to
  // the keyboard tab. The panel is always mounted, so it owns both the tab
  // selection and the open state.
  function onOpenSettingsKeyboard() {
    activeTab.value = 'keyboard'
    ui.settingsOpen = true
  }

  onMounted(() => {
    window.addEventListener('dinotty:open-settings-keyboard', onOpenSettingsKeyboard)
    window.addEventListener('resize', updateTabsOverflow)
    nextTick(updateTabsOverflow)
  })
  onBeforeUnmount(() => {
    window.removeEventListener('dinotty:open-settings-keyboard', onOpenSettingsKeyboard)
    window.removeEventListener('resize', updateTabsOverflow)
  })

  // Re-measure when the panel opens (it is mounted while closed).
  watch(options.open, (open) => {
    if (!open) return
    nextTick(updateTabsOverflow)
  })

  return { activeTab, tabsRef, tabsOverflow, updateTabsOverflow, onTabKeydown, openAbout }
}
