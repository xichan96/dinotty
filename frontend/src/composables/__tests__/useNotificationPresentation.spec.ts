import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { cloneSettings, gate, memoryStorage } from './notificationPresentationTestHelpers'

vi.mock('../app/useTransport', () => ({ isTauri: () => false }))

import { __setSettingsLoadedForTest, settings as serverSettings } from '../settings/useSettings'
import {
  __resetNotificationPresentationForTest,
  isInQuietHours,
  NOTIFICATION_PRESENTATION_MIGRATION_KEY,
  NOTIFICATION_PRESENTATION_STORAGE_KEY,
  useNotificationPresentation,
} from '../notification/useNotificationPresentation'

beforeEach(() => {
  vi.stubGlobal('localStorage', memoryStorage())
  __setSettingsLoadedForTest(true)
  __resetNotificationPresentationForTest()
  ;(serverSettings as any).notification = {
    enabled: true,
    bell: { enabled: true, debounce_ms: 300 },
    osc_notify: true,
    command_complete: { enabled: false, threshold_seconds: 10 },
    keyword_match: [],
    hooks: [],
    channels: { sound: true, vibration: true, popup: true, panel: true, tab_indicator: true },
    sounds: cloneSettings().sounds,
  }
})

afterEach(() => {
  __resetNotificationPresentationForTest()
  vi.useRealTimers()
  vi.stubGlobal('localStorage', memoryStorage())
})

describe('presentationGate output vector', () => {
  it('composes base, E1, active-leaf, D2, and E5 across a Cartesian sweep', () => {
    for (let channelMask = 0; channelMask < 32; channelMask++) {
      for (const presentationEnabled of [false, true]) {
        for (const dndLevel of ['normal', 'dot_sound', 'silent'] as const) {
          for (const focusedPane of [false, true]) {
            for (const foreground of [false, true]) {
              for (const ignoreCurrentTab of [false, true]) {
                for (const activeTabMember of [false, true]) {
                  for (const quiet of [false, true]) {
                    const settings = cloneSettings()
                    settings.presentation_enabled = presentationEnabled
                    settings.channels = {
                      sound: !!(channelMask & 1),
                      vibration: !!(channelMask & 2),
                      popup: !!(channelMask & 4),
                      panel: !!(channelMask & 8),
                      tab_indicator: !!(channelMask & 16),
                    }
                    settings.dnd_level = dndLevel
                    settings.ignore_current_tab = ignoreCurrentTab
                    settings.quiet_hours = quiet
                      ? { start: '11:00', end: '13:00' }
                      : { start: '22:00', end: '22:00' }

                    const expected = presentationEnabled
                      ? {
                          storeHistory: true,
                          showTabIndicator: settings.channels.tab_indicator,
                          showPopup: settings.channels.popup,
                          playSound: settings.channels.sound,
                          vibrate: settings.channels.vibration,
                        }
                      : {
                          storeHistory: false,
                          showTabIndicator: false,
                          showPopup: false,
                          playSound: false,
                          vibrate: false,
                        }
                    if (dndLevel === 'dot_sound') {
                      expected.showPopup = false
                      expected.vibrate = false
                    } else if (dndLevel === 'silent') {
                      expected.showPopup = false
                      expected.playSound = false
                      expected.vibrate = false
                    }
                    if (focusedPane && foreground) {
                      expected.showPopup = false
                      expected.playSound = false
                      expected.vibrate = false
                    }
                    if (ignoreCurrentTab && activeTabMember) expected.showPopup = false
                    if (quiet) {
                      expected.showPopup = false
                      expected.playSound = false
                      expected.vibrate = false
                    }

                    expect(
                      gate(settings, {
                        focusedPaneId: focusedPane ? 'pane-a' : 'pane-b',
                        activeTabPaneIds: activeTabMember ? ['pane-a'] : [],
                        foreground,
                      })
                    ).toEqual(expected)
                  }
                }
              }
            }
          }
        }
      }
    }
  })

  it('seeds every base channel for every toggle combination and disables all when presentation is off', () => {
    for (let mask = 0; mask < 32; mask++) {
      for (const enabled of [false, true]) {
        const settings = cloneSettings()
        settings.presentation_enabled = enabled
        settings.channels = {
          sound: !!(mask & 1),
          vibration: !!(mask & 2),
          popup: !!(mask & 4),
          panel: !!(mask & 8),
          tab_indicator: !!(mask & 16),
        }
        const output = gate(settings)
        expect(output).toEqual(
          enabled
            ? {
                storeHistory: true,
                showTabIndicator: settings.channels.tab_indicator,
                showPopup: settings.channels.popup,
                playSound: settings.channels.sound,
                vibrate: settings.channels.vibration,
              }
            : {
                storeHistory: false,
                showTabIndicator: false,
                showPopup: false,
                playSound: false,
                vibrate: false,
              }
        )
      }
    }
  })

  it.each([
    [false, true],
    [true, false],
  ])('keeps popup=%s independent from panel=%s while history stays enabled', (popup, panel) => {
    const settings = cloneSettings()
    settings.channels.popup = popup
    settings.channels.panel = panel

    expect(gate(settings)).toMatchObject({ showPopup: popup, storeHistory: true })
  })

  it.each([
    ['normal', { showPopup: true, playSound: true, vibrate: true }],
    ['dot_sound', { showPopup: false, playSound: true, vibrate: false }],
    ['silent', { showPopup: false, playSound: false, vibrate: false }],
  ] as const)('applies E1 %s without changing history or indicator', (level, emit) => {
    const settings = cloneSettings()
    settings.dnd_level = level
    expect(gate(settings)).toEqual({ storeHistory: true, showTabIndicator: true, ...emit })
  })

  it('silences popup/sound/vibration for the focused foreground leaf only', () => {
    const output = gate(cloneSettings(), {
      paneId: 'leaf-a',
      focusedPaneId: 'leaf-a',
      activeTabPaneIds: ['leaf-a'],
      foreground: true,
    })
    expect(output).toEqual({
      storeHistory: true,
      showTabIndicator: true,
      showPopup: false,
      playSound: false,
      vibrate: false,
    })
  })

  it('D2 clears popup only for a background split leaf in the active tab', () => {
    const settings = cloneSettings()
    settings.ignore_current_tab = true
    const output = gate(settings, {
      paneId: 'leaf-b',
      focusedPaneId: 'leaf-a',
      activeTabPaneIds: ['tab-a', 'leaf-a', 'leaf-b'],
      foreground: true,
    })
    expect(output).toMatchObject({ showPopup: false, playSound: true, vibrate: true })
  })
})

describe('quiet hours', () => {
  it('uses half-open normal-window boundaries', () => {
    const quiet = { start: '09:30', end: '11:00' }
    expect(isInQuietHours(quiet, new Date(2026, 6, 16, 9, 30))).toBe(true)
    expect(isInQuietHours(quiet, new Date(2026, 6, 16, 11, 0))).toBe(false)
  })

  it('handles both sides of a cross-midnight window', () => {
    const quiet = { start: '22:00', end: '06:00' }
    expect(isInQuietHours(quiet, new Date(2026, 6, 16, 23, 30))).toBe(true)
    expect(isInQuietHours(quiet, new Date(2026, 6, 17, 1, 30))).toBe(true)
    expect(isInQuietHours(quiet, new Date(2026, 6, 17, 6, 0))).toBe(false)
  })

  it('treats equal start/end as never quiet', () => {
    const quiet = { start: '00:00', end: '00:00' }
    expect(isInQuietHours(quiet, new Date(2026, 6, 16, 0, 0))).toBe(false)
    expect(isInQuietHours(quiet, new Date(2026, 6, 16, 12, 0))).toBe(false)
  })

  it('clears all emit channels while preserving history and indicator', () => {
    const settings = cloneSettings()
    settings.quiet_hours = { start: '09:00', end: '17:00' }
    expect(gate(settings, { now: new Date(2026, 6, 16, 10, 0) })).toEqual({
      storeHistory: true,
      showTabIndicator: true,
      showPopup: false,
      playSound: false,
      vibrate: false,
    })
  })
})

describe('guarded local presentation store', () => {
  it('keeps functioning in memory when localStorage throws', () => {
    vi.stubGlobal('localStorage', {
      getItem: () => {
        throw new Error('private mode')
      },
      setItem: () => {
        throw new Error('private mode')
      },
      removeItem: () => {
        throw new Error('private mode')
      },
    })
    __resetNotificationPresentationForTest()
    const store = useNotificationPresentation()
    store.settings.dnd_level = 'silent'
    expect(store.settings.dnd_level).toBe('silent')
    expect(store.isEphemeral.value).toBe(true)
  })

  it('deletes malformed JSON instead of crashing', () => {
    localStorage.setItem(NOTIFICATION_PRESENTATION_STORAGE_KEY, '{bad json')
    const removeSpy = vi.spyOn(localStorage, 'removeItem')
    expect(() => useNotificationPresentation()).not.toThrow()
    expect(removeSpy).toHaveBeenCalledWith(NOTIFICATION_PRESENTATION_STORAGE_KEY)
  })

  it('upgrades stored settings missing channels.popup to true without losing other values', () => {
    const stored = cloneSettings() as any
    delete stored.channels.popup
    stored.channels.sound = false
    stored.channels.vibration = false
    stored.channels.panel = false
    stored.channels.tab_indicator = false
    stored.dnd_level = 'silent'
    localStorage.setItem(NOTIFICATION_PRESENTATION_MIGRATION_KEY, '1')
    localStorage.setItem(
      NOTIFICATION_PRESENTATION_STORAGE_KEY,
      JSON.stringify({ version: 1, settings: stored })
    )

    const loaded = useNotificationPresentation().settings

    expect(loaded.channels).toEqual({
      sound: false,
      vibration: false,
      popup: true,
      panel: false,
      tab_indicator: false,
    })
    expect(loaded.dnd_level).toBe('silent')
  })

  it('rejects stored settings with a non-boolean channels.popup', () => {
    const stored = cloneSettings() as any
    stored.channels.popup = 'yes'
    localStorage.setItem(NOTIFICATION_PRESENTATION_MIGRATION_KEY, '1')
    localStorage.setItem(
      NOTIFICATION_PRESENTATION_STORAGE_KEY,
      JSON.stringify({ version: 1, settings: stored })
    )
    const removeSpy = vi.spyOn(localStorage, 'removeItem')

    useNotificationPresentation()

    expect(removeSpy).toHaveBeenCalledWith(NOTIFICATION_PRESENTATION_STORAGE_KEY)
  })

  it('exposes ephemeral mode when the migration marker cannot be written', () => {
    const values = new Map<string, string>()
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => values.get(key) ?? null,
      removeItem: (key: string) => {
        values.delete(key)
      },
      setItem: (key: string, value: string) => {
        if (key === NOTIFICATION_PRESENTATION_MIGRATION_KEY) throw new Error('quota')
        values.set(key, value)
      },
    })
    __resetNotificationPresentationForTest()
    expect(useNotificationPresentation().isEphemeral.value).toBe(true)
    expect(values.has(NOTIFICATION_PRESENTATION_MIGRATION_KEY)).toBe(false)
    expect(values.has(NOTIFICATION_PRESENTATION_STORAGE_KEY)).toBe(false)
  })

  it('migrates server presentation fields exactly once and ignores later server changes', () => {
    ;(serverSettings as any).notification = {
      ...(serverSettings.notification as any),
      channels: { sound: false, vibration: true, panel: false, tab_indicator: true },
      sounds: cloneSettings().sounds,
    }
    let store = useNotificationPresentation()
    expect(store.settings.channels).toEqual({
      sound: false,
      vibration: true,
      popup: false,
      panel: false,
      tab_indicator: true,
    })
    expect(localStorage.getItem(NOTIFICATION_PRESENTATION_MIGRATION_KEY)).toBe('1')
    ;(serverSettings as any).notification = {
      ...(serverSettings.notification as any),
      channels: { sound: true, vibration: false, panel: true, tab_indicator: false },
      sounds: cloneSettings().sounds,
    }
    __resetNotificationPresentationForTest()
    store = useNotificationPresentation()
    expect(store.settings.channels).toEqual({
      sound: false,
      vibration: true,
      popup: false,
      panel: false,
      tab_indicator: true,
    })
  })

  it.each([
    { legacyPopup: false, legacyPanel: true, expectedPopup: false },
    { legacyPopup: true, legacyPanel: false, expectedPopup: true },
    { legacyPopup: undefined, legacyPanel: false, expectedPopup: false },
    { legacyPopup: undefined, legacyPanel: true, expectedPopup: true },
    { legacyPopup: undefined, legacyPanel: undefined, expectedPopup: true },
  ])(
    'migrates legacy popup=$legacyPopup panel=$legacyPanel to popup=$expectedPopup',
    ({ legacyPopup, legacyPanel, expectedPopup }) => {
      ;(serverSettings.notification as any).channels = {
        sound: true,
        vibration: true,
        tab_indicator: true,
        ...(legacyPopup === undefined ? {} : { popup: legacyPopup }),
        ...(legacyPanel === undefined ? {} : { panel: legacyPanel }),
      }

      expect(useNotificationPresentation().settings.channels.popup).toBe(expectedPopup)
    }
  )

  it('waits for successful settings load before seeding real server values', () => {
    __setSettingsLoadedForTest(false)
    __resetNotificationPresentationForTest()
    const store = useNotificationPresentation()
    expect(store.settings.channels.sound).toBe(true)
    expect(localStorage.getItem(NOTIFICATION_PRESENTATION_STORAGE_KEY)).toBeNull()
    expect(localStorage.getItem(NOTIFICATION_PRESENTATION_MIGRATION_KEY)).toBeNull()
    ;(serverSettings.notification as any).channels = {
      sound: false,
      vibration: false,
      panel: true,
      tab_indicator: false,
    }
    __setSettingsLoadedForTest(true)

    expect(store.settings.channels).toEqual({
      sound: false,
      vibration: false,
      popup: true,
      panel: true,
      tab_indicator: false,
    })
    expect(localStorage.getItem(NOTIFICATION_PRESENTATION_MIGRATION_KEY)).toBe('1')
  })

  it('keeps marker-failure edits ephemeral and retries fresh server migration next session', () => {
    const values = new Map<string, string>()
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => values.get(key) ?? null,
      removeItem: (key: string) => {
        values.delete(key)
      },
      setItem: (key: string, value: string) => {
        if (key === NOTIFICATION_PRESENTATION_MIGRATION_KEY) throw new Error('quota')
        values.set(key, value)
      },
    })
    __resetNotificationPresentationForTest()
    let store = useNotificationPresentation()
    store.settings.channels.sound = false
    expect(store.isEphemeral.value).toBe(true)
    expect(values.has(NOTIFICATION_PRESENTATION_MIGRATION_KEY)).toBe(false)
    expect(values.has(NOTIFICATION_PRESENTATION_STORAGE_KEY)).toBe(false)

    __resetNotificationPresentationForTest()
    store = useNotificationPresentation()
    expect(store.settings.channels.sound).toBe(true)
    expect(store.isEphemeral.value).toBe(true)
    expect(values.has(NOTIFICATION_PRESENTATION_MIGRATION_KEY)).toBe(false)
    expect(values.has(NOTIFICATION_PRESENTATION_STORAGE_KEY)).toBe(false)
  })
})