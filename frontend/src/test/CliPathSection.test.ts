import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import CliPathSection from '../components/settings/CliPathSection.vue'
import { settings } from '../composables/settings/useSettings'

// The card must never present a path a shell cannot run as "the command".
// Until a `dinotty` resolves on PATH, the row is just the planned location.

const NOT_INSTALLED = {
  platform: 'macos',
  cliPath: '/Applications/Dinotty.app/Contents/MacOS/dinotty',
  installPath: '/usr/local/bin/dinotty',
  onPath: false,
  installed: false,
  canInstall: true,
  requiresAdmin: true,
}

const ON_PATH = {
  ...NOT_INSTALLED,
  commandPath: '/Users/me/.local/bin/dinotty',
  onPath: true,
  installed: false,
  canInstall: false,
  // The app still lives outside /Applications, but the command works, so the
  // install-blocked note must not contradict the "available" hint.
  supportReason: 'unstableInstallLocation',
}

let wrapper: VueWrapper | null = null
let invoke: ReturnType<typeof vi.fn>

beforeEach(() => {
  wrapper?.unmount()
  wrapper = null
  settings.locale = 'en'
  invoke = vi.fn()
  ;(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = { invoke }
})

afterEach(() => {
  wrapper?.unmount()
  wrapper = null
  delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__
})

async function mountWith(status: object) {
  invoke.mockResolvedValue(status)
  wrapper = mount(CliPathSection)
  await flushPromises()
  return wrapper
}

describe('CliPathSection', () => {
  it('labels the planned path as a location when no command resolves', async () => {
    const w = await mountWith(NOT_INSTALLED)

    expect(w.get('label').text()).toBe('Install location')
    expect(w.text()).toContain('/usr/local/bin/dinotty')
    expect(w.get('[data-testid="cli-path-install"]').text()).toBe('Add to PATH')
  })

  it('labels a resolved path as the command and hides the install button', async () => {
    const w = await mountWith(ON_PATH)

    expect(w.get('label').text()).toBe('Command')
    expect(w.text()).toContain('/Users/me/.local/bin/dinotty')
    expect(w.find('[data-testid="cli-path-install"]').exists()).toBe(false)
    expect(w.text()).toContain('dinotty is available on your PATH.')
    expect(w.text()).not.toContain('Move Dinotty to /Applications')
  })

  it('explains why installation is blocked instead of offering a button', async () => {
    const w = await mountWith({
      ...NOT_INSTALLED,
      canInstall: false,
      supportReason: 'unstableInstallLocation',
    })

    expect(w.get('label').text()).toBe('Install location')
    expect(w.find('[data-testid="cli-path-install"]').exists()).toBe(false)
    expect(w.text()).toContain('Move Dinotty to /Applications')
  })
})
