import { computed, type Ref } from 'vue'
import type { AutostartStatus } from './useAutostart'

export interface AutostartCardOptions {
  status: Ref<AutostartStatus | null>
  requesting: Ref<boolean>
  setEnabled: (enabled: boolean, confirm?: () => Promise<boolean>) => Promise<unknown> | unknown
  t: (key: string) => string
  confirm?: (message: string, options: { danger: boolean }) => Promise<boolean>
}

/** Known-benign warnings the card deliberately does not show. */
const HIDDEN_WARNINGS = new Set([
  'pathMoveBreaksRegistration',
  'desktopEnvironmentDependent',
  'systemMaySuppress',
])

/**
 * The General settings autostart card: when the toggle is actionable, which
 * hints to show, and the confirm-before-enabling flow for portable builds.
 *
 * Split from `GeneralTab.vue` so the state mapping is testable without mounting
 * the whole settings page.
 */
export function useAutostartCard(opts: AutostartCardOptions) {
  let confirmPortableRoute = opts.confirm

  const toggleDisabled = computed(() => {
    const status = opts.status.value
    if (!status || opts.requesting.value || status.state === 'error') return true
    return status.state === 'onCurrent' ? !status.canDisable : !status.canEnable
  })

  const supportText = computed(() => {
    const reason = opts.status.value?.supportReason
    return reason ? opts.t(`autostart.support.${reason}`) : ''
  })

  const stateErrorText = computed(() => {
    const error = opts.status.value?.stateError
    return error ? opts.t(`autostart.stateError.${error}`) : ''
  })

  const warnings = computed(() =>
    (opts.status.value?.warnings ?? []).filter((warning) => !HIDDEN_WARNINGS.has(warning))
  )

  async function confirmPortable(): Promise<boolean> {
    const messageKey =
      opts.status.value?.packageKind === 'linuxAppImage'
        ? 'autostart.portableConfirm.appImage'
        : 'autostart.portableConfirm.windows'
    return confirmPortableRoute
      ? confirmPortableRoute(opts.t(messageKey), { danger: false })
      : false
  }

  function enable(): void {
    void opts.setEnabled(true, confirmPortable)
  }

  function disable(): void {
    void opts.setEnabled(false)
  }

  async function onToggle(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement
    await opts.setEnabled(input.checked, confirmPortable)
    input.checked = opts.status.value?.state === 'onCurrent'
  }

  /** Tests inject their own confirm; the component leaves the default. */
  function setConfirm(
    confirm: (message: string, options: { danger: boolean }) => Promise<boolean>
  ) {
    confirmPortableRoute = confirm
  }

  return {
    toggleDisabled,
    supportText,
    stateErrorText,
    warnings,
    confirmPortable,
    enable,
    disable,
    onToggle,
    setConfirm,
  }
}
