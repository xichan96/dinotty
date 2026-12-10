import {
  DEFAULT_NOTIFICATION_PRESENTATION_SETTINGS,
  presentationGate,
  type NotificationPresentationSettings,
} from '../notification/useNotificationPresentation'

export function memoryStorage(): Storage {
  const values = new Map<string, string>()
  return {
    get length() {
      return values.size
    },
    clear: () => values.clear(),
    getItem: (key) => values.get(key) ?? null,
    key: (index) => [...values.keys()][index] ?? null,
    removeItem: (key) => {
      values.delete(key)
    },
    setItem: (key, value) => {
      values.set(key, String(value))
    },
  }
}

export function cloneSettings(): NotificationPresentationSettings {
  return JSON.parse(JSON.stringify(DEFAULT_NOTIFICATION_PRESENTATION_SETTINGS))
}

export function gate(
  settings: NotificationPresentationSettings,
  overrides: Partial<{
    paneId: string
    focusedPaneId: string | null
    activeTabPaneIds: string[]
    foreground: boolean
    now: Date
  }> = {}
) {
  return presentationGate(
    { paneId: overrides.paneId ?? 'pane-a', severity: 'info' },
    {
      settings,
      focusedPaneId: overrides.focusedPaneId ?? null,
      activeTabPaneIds: overrides.activeTabPaneIds ?? [],
      isAppForeground: overrides.foreground ?? false,
      now: () => overrides.now ?? new Date(2026, 6, 16, 12, 0),
    }
  )
}