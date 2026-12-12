import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useCliPath } from '../composables/ui/useCliPath'

const NOT_INSTALLED = {
  platform: 'macos',
  cliPath: '/Applications/Dinotty.app/Contents/MacOS/dinotty',
  installPath: '/usr/local/bin/dinotty',
  onPath: false,
  installed: false,
  canInstall: true,
  requiresAdmin: true,
}

const INSTALLED = {
  ...NOT_INSTALLED,
  commandPath: '/usr/local/bin/dinotty',
  onPath: true,
  installed: true,
  canInstall: false,
}

describe('useCliPath', () => {
  let invoke: ReturnType<typeof vi.fn>

  beforeEach(() => {
    invoke = vi.fn()
    ;(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = { invoke }
  })

  afterEach(() => {
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__
  })

  it('exposes the bundled command only on desktop Tauri', async () => {
    invoke.mockResolvedValueOnce(NOT_INSTALLED)
    const cli = useCliPath()
    await cli.refresh()

    expect(invoke).toHaveBeenCalledWith('cli_path_status', {})
    expect(cli.visible.value).toBe(true)
    expect(cli.status.value?.canInstall).toBe(true)
  })

  it('updates the status after an install and surfaces operation errors', async () => {
    invoke.mockResolvedValueOnce(NOT_INSTALLED)
    const cli = useCliPath()
    await cli.refresh()

    invoke.mockResolvedValueOnce({ status: INSTALLED })
    await expect(cli.install('Install the CLI?')).resolves.toBe(true)
    expect(invoke).toHaveBeenLastCalledWith('install_cli_path', { prompt: 'Install the CLI?' })
    expect(cli.status.value?.onPath).toBe(true)
    expect(cli.operationError.value).toBeNull()

    invoke.mockResolvedValueOnce({ status: NOT_INSTALLED, operationError: 'canceled' })
    await expect(cli.install('Install the CLI?')).resolves.toBe(false)
    expect(cli.operationError.value).toBe('canceled')
  })

  it('does not show a card when the status has no CLI path', async () => {
    invoke.mockResolvedValueOnce({
      platform: 'unknown',
      onPath: false,
      installed: false,
      canInstall: false,
      requiresAdmin: false,
      supportReason: 'cliMissing',
    })
    const cli = useCliPath()
    await cli.refresh()

    expect(cli.visible.value).toBe(false)
  })
})
