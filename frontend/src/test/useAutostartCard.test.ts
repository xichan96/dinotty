import { describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import { useAutostartCard } from '../composables/ui/useAutostartCard'
import type { AutostartStatus } from '../composables/ui/useAutostart'

function status(overrides: Partial<AutostartStatus> = {}): AutostartStatus {
  return {
    packageKind: 'macosInstalledApp',
    canEnable: true,
    canDisable: true,
    state: 'off',
    warnings: [],
    ...overrides,
  }
}

function setup(initial: AutostartStatus | null, t: (key: string) => string = (key) => key) {
  const state = ref<AutostartStatus | null>(initial)
  const requesting = ref(false)
  const setEnabled = vi.fn(async () => {})
  const card = useAutostartCard({ status: state, requesting, setEnabled, t })
  return { state, requesting, setEnabled, ...card }
}

describe('useAutostartCard', () => {
  it('disables the toggle while unknown, requesting, errored, or not actionable', () => {
    expect(setup(null).toggleDisabled.value).toBe(true)
    expect(setup(status({ state: 'error' })).toggleDisabled.value).toBe(true)

    const requesting = setup(status())
    requesting.requesting.value = true
    expect(requesting.toggleDisabled.value).toBe(true)

    expect(setup(status({ state: 'onCurrent', canDisable: false })).toggleDisabled.value).toBe(true)
    expect(setup(status({ state: 'off', canEnable: false })).toggleDisabled.value).toBe(true)
    expect(setup(status({ state: 'off', canEnable: true })).toggleDisabled.value).toBe(false)
  })

  it('translates the support reason and state error, and hides known-benign warnings', () => {
    const card = setup(
      status({
        supportReason: 'unsupportedPlatform',
        stateError: 'registrationUnreadable',
        warnings: [
          'pathMoveBreaksRegistration',
          'desktopEnvironmentDependent',
          'systemMaySuppress',
          'removableVolumeMayBeUnavailable',
        ],
      })
    )
    expect(card.supportText.value).toBe('autostart.support.unsupportedPlatform')
    expect(card.stateErrorText.value).toBe('autostart.stateError.registrationUnreadable')
    expect(card.warnings.value).toEqual(['removableVolumeMayBeUnavailable'])
  })

  it('re-enables the checkbox according to the resulting state', async () => {
    const card = setup(status({ state: 'off' }))
    const input = { checked: true } as HTMLInputElement

    await card.onToggle({ target: input } as unknown as Event)

    expect(card.setEnabled).toHaveBeenCalledWith(true, expect.any(Function))
    expect(input.checked).toBe(false)
  })

  it('asks for confirmation on portable packages', async () => {
    const confirm = vi.fn(async () => true)
    const card = setup(status({ packageKind: 'linuxAppImage' }))
    card.setConfirm(confirm)

    await card.confirmPortable()

    expect(confirm).toHaveBeenCalledWith('autostart.portableConfirm.appImage', { danger: false })
  })
})
