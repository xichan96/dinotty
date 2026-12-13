import { computed, ref, watch } from 'vue'
import { isTauri, tauriInvoke } from '../app/useTransport'
import { isDesktopTauri } from './useAutostart'
import { useOnboardingTour } from '../onboarding/useOnboardingTour'

export type CliPathPlatform = 'macos' | 'windows' | 'linuxDeb' | 'linuxAppImage' | 'unknown'

export type CliPathSupportReason =
  | 'cliMissing'
  | 'unsupportedPlatform'
  | 'unstableInstallLocation'
  | 'commandConflict'
  | 'pathDirectoryNotOnPath'
  | 'homeDirectoryUnavailable'

export type CliPathOperationError =
  'notAllowed' | 'installFailed' | 'canceled' | 'verificationFailed'

export interface CliPathStatus {
  platform: CliPathPlatform
  cliPath?: string
  commandPath?: string
  installPath?: string
  onPath: boolean
  installed: boolean
  canInstall: boolean
  requiresAdmin: boolean
  supportReason?: CliPathSupportReason
}

export interface CliPathResult {
  status: CliPathStatus
  operationError?: CliPathOperationError
}

/** Status and install action for the bundled `dinotty` command. */
export function useCliPath() {
  const status = ref<CliPathStatus | null>(null)
  const loading = ref(false)
  const requesting = ref(false)
  const operationError = ref<CliPathOperationError | null>(null)

  const visible = computed(() => {
    const value = status.value
    if (!isDesktopTauri() || !value) return false
    return !!value.cliPath && value.platform !== 'unknown'
  })

  async function refresh(): Promise<void> {
    if (!isDesktopTauri() || requesting.value) return
    loading.value = true
    try {
      status.value = (await tauriInvoke('cli_path_status')) as CliPathStatus
    } catch {
      // A browser, mobile shell, or older desktop backend must not leave a
      // broken card behind.
      status.value = null
    } finally {
      loading.value = false
    }
  }

  async function install(prompt: string): Promise<boolean> {
    if (requesting.value || !status.value) return false
    requesting.value = true
    operationError.value = null
    try {
      const result = (await tauriInvoke('install_cli_path', { prompt })) as CliPathResult
      status.value = result.status
      operationError.value = result.operationError ?? null
      return !result.operationError
    } catch {
      operationError.value = 'installFailed'
      try {
        status.value = (await tauriInvoke('cli_path_status')) as CliPathStatus
      } catch {
        status.value = null
      }
      return false
    } finally {
      requesting.value = false
    }
  }

  return { status, loading, requesting, operationError, visible, refresh, install }
}

let autoPromptStarted = false

/**
 * macOS first-launch hook: the backend offers the administrator prompt once per
 * installation and records a marker on cancel. This is a no-op on other
 * platforms and in browser/mobile clients.
 */
export function startCliPathAutoPrompt(
  prompt: string,
  onDesktop: () => boolean = isDesktopTauri
): void {
  if (autoPromptStarted || !onDesktop() || !isTauri()) return
  autoPromptStarted = true

  const promptNow = () => {
    void tauriInvoke('prompt_cli_path_once', { prompt }).catch(() => {})
  }
  const tour = useOnboardingTour()
  // Let the first paint finish before a system permission dialog can cover it.
  setTimeout(() => {
    if (!tour.visible.value) {
      promptNow()
      return
    }
    // The first-run tour also opens shortly after startup. A password dialog on
    // top of it is hostile, so wait until the user finishes or skips it.
    const stop = watch(tour.visible, (visible) => {
      if (visible) return
      stop()
      promptNow()
    })
  }, 2500)
}
