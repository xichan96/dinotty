// Per-plugin preference mutations from the Plugins settings tab: toolbar
// visibility, open mode, floating opacity and overlay visibility. Reading and
// writing `settings.plugin_prefs` and persisting it live here; the component
// only renders the controls.
import { useSettings } from '../settings/useSettings'
import { usePluginOverlaysStore } from '../../stores/pluginOverlays'

export const FLOAT_OPACITY_MIN = 0.3
export const FLOAT_OPACITY_MAX = 1

type OpenMode = 'tab' | 'floating' | 'pane'

function defaultPrefs() {
  return {
    hidden_toolbar: [] as string[],
    hidden_overlays: [] as string[],
    show_incompatible: false,
  }
}

export function usePluginPrefs() {
  const { settings, saveSettings } = useSettings()
  const overlayStore = usePluginOverlaysStore()

  function hiddenToolbarIncludes(id: string): boolean {
    return (settings.plugin_prefs?.hidden_toolbar ?? []).includes(id)
  }

  async function toggleToolbarVisible(id: string, visible: boolean) {
    const current = settings.plugin_prefs?.hidden_toolbar ?? []
    const next = visible ? current.filter((x) => x !== id) : [...current, id]
    settings.plugin_prefs = {
      ...(settings.plugin_prefs ?? defaultPrefs()),
      hidden_toolbar: next,
    }
    await saveSettings()
  }

  function openModeOf(pluginId: string): OpenMode {
    const stored = settings.plugin_prefs?.open_modes?.[pluginId]
    return stored === 'floating' || stored === 'pane' ? stored : 'tab'
  }

  function onOpenModeChange(pluginId: string, value: string): void {
    const mode: OpenMode = value === 'floating' || value === 'pane' ? value : 'tab'
    settings.plugin_prefs = {
      ...(settings.plugin_prefs ?? defaultPrefs()),
      open_modes: { ...settings.plugin_prefs?.open_modes, [pluginId]: mode },
    }
    void saveSettings()
  }

  function floatOpacityOf(pluginId: string): number {
    const raw = settings.plugin_prefs?.float_opacity?.[pluginId]
    if (typeof raw !== 'number' || !Number.isFinite(raw)) return FLOAT_OPACITY_MAX
    return Math.min(FLOAT_OPACITY_MAX, Math.max(FLOAT_OPACITY_MIN, raw))
  }

  function floatOpacityPercent(pluginId: string): number {
    return Math.round(floatOpacityOf(pluginId) * 100)
  }

  /** Apply live while dragging; the value is persisted on the range `change`. */
  function onFloatOpacityInput(pluginId: string, raw: string): void {
    const value = Number(raw)
    if (!Number.isFinite(value)) return
    const prefs = settings.plugin_prefs ?? {
      ...defaultPrefs(),
      open_modes: {},
      float_opacity: {},
    }
    settings.plugin_prefs = {
      ...prefs,
      float_opacity: {
        ...(prefs.float_opacity ?? {}),
        [pluginId]: Math.min(FLOAT_OPACITY_MAX, Math.max(FLOAT_OPACITY_MIN, value)),
      },
    }
  }

  function onFloatOpacityCommit(): void {
    void saveSettings()
  }

  function hiddenOverlayIncludes(id: string): boolean {
    return (settings.plugin_prefs?.hidden_overlays ?? []).includes(id)
  }

  /** 'overlay-demo:fab' -> 'Fab' */
  function overlayName(id: string): string {
    const short = id.split(':').pop() ?? id
    return short.charAt(0).toUpperCase() + short.slice(1)
  }

  function onToggleOverlay(id: string, visible: boolean) {
    overlayStore.setUserVisible(id, visible)
    void saveSettings()
  }

  return {
    hiddenToolbarIncludes,
    toggleToolbarVisible,
    openModeOf,
    onOpenModeChange,
    floatOpacityOf,
    floatOpacityPercent,
    onFloatOpacityInput,
    onFloatOpacityCommit,
    hiddenOverlayIncludes,
    overlayName,
    onToggleOverlay,
  }
}
