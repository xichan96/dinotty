import { describe, it, expect, beforeEach, vi } from 'vitest'

const generalMocks = vi.hoisted(() => ({
  authFetch: vi.fn(),
  tauriInvoke: vi.fn(),
  isTauri: false,
  uploadStatus: 200,
  defaultDir: '/tmp/dinotty',
}))

// Stub out the side-effecting module APIs that GeneralTab touches in
// onMounted. We don't want real network calls, QR code rendering, or
// clipboard IO in unit tests.
vi.mock('../composables/shared/apiBase', () => ({
  apiUrl: (path: string) => path,
  authFetch: generalMocks.authFetch,
  getAuthToken: () => '',
  setAuthToken: () => {},
  getApiBase: async () => 'http://127.0.0.1:7681',
  fetchServerToken: async () => '',
  hasAuthToken: () => true,
}))

vi.mock('../composables/app/useTransport', () => ({
  isTauri: () => generalMocks.isTauri,
  tauriInvoke: generalMocks.tauriInvoke,
}))

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}))

vi.mock('qrcode', () => ({
  default: { toCanvas: vi.fn() },
  toCanvas: vi.fn(),
}))

vi.mock('../utils/clipboard', () => ({
  copyToClipboard: vi.fn(async () => true),
}))

vi.mock('../composables/ui/useConfirm', () => ({
  uiConfirm: (message: string) => window.confirm(message),
  confirmState: {
    visible: false,
    title: '',
    message: '',
    confirmText: 'OK',
    cancelText: 'Cancel',
    danger: true,
    resolve: null,
  },
  confirmResolve: vi.fn(),
  confirmCancel: vi.fn(),
}))

import { flushPromises, mount } from '@vue/test-utils'
import { nextTick } from 'vue'
import GeneralTab from '../components/settings/GeneralTab.vue'
import ShellPicker from '../components/settings/ShellPicker.vue'
import { __resetSettingsLoadStateForTest, loadSettings, settings } from '../composables/settings/useSettings'

// Spec: openspec/changes/confirm-before-close-tab/spec.md
//   "### Requirement: Setting UI In General Settings"
// GeneralTab must expose a toggle bound to settings.confirm_before_close_tab.

describe('GeneralTab - confirm-before-close-tab toggle', () => {
  beforeEach(async () => {
    // Reset the shared reactive settings to the documented default.
    settings.confirm_before_close_tab = true
    settings.inherit_cwd_for_new_tab = false
    settings.space_confirms_dialogs = false
    settings.workspace_badge_mode = null
    settings.preview_open_modes = {}
    settings.upload_dir = ''
    settings.shell = 'auto'
    settings.shell_path = null
    settings.wsl_distro = null
    generalMocks.uploadStatus = 200
    generalMocks.isTauri = false
    generalMocks.tauriInvoke.mockReset()
    generalMocks.defaultDir = '/tmp/dinotty'
    generalMocks.authFetch.mockReset()
    generalMocks.authFetch.mockImplementation(async (url: string, init?: RequestInit) => {
      if (url === '/api/uploads/default-dir') {
        return response({ default_dir: generalMocks.defaultDir })
      }
      if (url === '/api/uploads') {
        return response(
          { saved: [], managed: true, foreign: false, empty: true },
          generalMocks.uploadStatus
        )
      }
      if (url === '/api/info') return response({ lan_ip: '127.0.0.1', port: 7681 })
      if (url === '/api/qr-code') return response({ code: '' })
      if (url === '/api/settings' && init?.method === 'PUT') return response({})
      return response({})
    })
    __resetSettingsLoadStateForTest()
    await loadSettings()
  })

  it('renders a toggle input bound to settings.confirm_before_close_tab', () => {
    const wrapper = mount(GeneralTab)
    const input = wrapper.find<HTMLInputElement>(
      'input[type="checkbox"][data-setting="confirm-before-close-tab"]'
    )
    expect(input.exists()).toBe(true)
    // Initial value mirrors reactive default (true).
    expect(input.element.checked).toBe(true)
  })

  it('offers the native preview window mode only in the desktop shell', async () => {
    generalMocks.isTauri = false
    const web = mount(GeneralTab)
    await flush()
    expect(web.findAll('option[value="window"]')).toHaveLength(0)
    web.unmount()

    generalMocks.isTauri = true
    const desktop = mount(GeneralTab)
    await flush()
    expect(desktop.findAll('option[value="window"]')).toHaveLength(2)

    // Selecting it persists the mode for that kind.
    const files = desktop.get<HTMLSelectElement>('select[data-setting="preview-open-mode-files"]')
    await files.setValue('window')
    expect(settings.preview_open_modes?.files).toBe('window')

    desktop.unmount()
  })

  it('presents a stored window mode as the float it falls back to on web', async () => {
    generalMocks.isTauri = false
    settings.preview_open_modes = { files: 'window', web: 'window' }

    const wrapper = mount(GeneralTab)
    await flush()

    const files = wrapper.get<HTMLSelectElement>('select[data-setting="preview-open-mode-files"]')
    const web = wrapper.get<HTMLSelectElement>('select[data-setting="preview-open-mode-web"]')
    expect(files.element.value).toBe('floating')
    expect(web.element.value).toBe('floating')

    wrapper.unmount()
  })

  it('refreshes the access URL whenever the General settings tab becomes visible', async () => {
    const wrapper = mount(GeneralTab, { props: { visible: false } })

    expect(infoRequestCount()).toBe(0)

    await wrapper.setProps({ visible: true })
    await flushPromises()
    expect(infoRequestCount()).toBe(1)

    await wrapper.setProps({ visible: false })
    await wrapper.setProps({ visible: true })
    await flushPromises()
    expect(infoRequestCount()).toBe(2)
  })

  it('renders the opt-in new-tab cwd inheritance toggle', async () => {
    const wrapper = mount(GeneralTab)
    const input = wrapper.find<HTMLInputElement>(
      'input[type="checkbox"][data-setting="inherit-cwd-for-new-tab"]'
    )
    expect(input.exists()).toBe(true)
    expect(input.element.checked).toBe(false)

    await input.setValue(true)
    expect(settings.inherit_cwd_for_new_tab).toBe(true)
  })

  it('saves exact WSL selections and clears backend-specific stale fields', async () => {
    const wrapper = mount(GeneralTab)
    const picker = wrapper.findComponent(ShellPicker)

    picker.vm.$emit('select', { kind: 'wsl', distro: 'Ubuntu Dev' })
    await nextTick()
    expect(settings.shell).toBe('wsl')
    expect(settings.wsl_distro).toBe('Ubuntu Dev')

    settings.shell_path = '/old/custom/shell'
    picker.vm.$emit('select', { kind: 'powershell', distro: null })
    await nextTick()
    expect(settings.shell).toBe('powershell')
    expect(settings.wsl_distro).toBeNull()
    expect(settings.shell_path).toBeNull()
  })

  it('renders the behavior group title with a settings.group.behavior i18n key', () => {
    const wrapper = mount(GeneralTab)
    const input = wrapper.find<HTMLInputElement>(
      'input[type="checkbox"][data-setting="confirm-before-close-tab"]'
    )
    // The section-level "Behavior" header was redundant with the group
    // title and removed; the group title is the remaining heading.
    const group = input.element.closest('div.settings-group')
    expect(group).not.toBeNull()
    const header = group!.querySelector('.settings-group-title')
    expect(header).not.toBeNull()
    // The text should be one of the known translations (either zh or en),
    // not the raw key.
    const headerText = header!.textContent?.trim() ?? ''
    expect(headerText).not.toBe('settings.group.behavior')
    expect(headerText.length).toBeGreaterThan(0)
  })

  it('renders a hint paragraph for the new toggle', () => {
    const wrapper = mount(GeneralTab)
    const hint = wrapper.find('p.settings-hint[data-hint="confirm-before-close-tab"]')
    expect(hint.exists()).toBe(true)
    expect(hint.text().trim().length).toBeGreaterThan(0)
  })

  it('toggling the checkbox updates settings.confirm_before_close_tab', async () => {
    const wrapper = mount(GeneralTab)
    const input = wrapper.find<HTMLInputElement>(
      'input[type="checkbox"][data-setting="confirm-before-close-tab"]'
    )
    expect(input.exists()).toBe(true)

    // Sanity: starts at the default true.
    expect(settings.confirm_before_close_tab).toBe(true)

    // Flip it via v-model.
    await input.setValue(false)
    await nextTick()

    expect(settings.confirm_before_close_tab).toBe(false)
  })

  it('reflects an externally toggled settings.confirm_before_close_tab back into the checkbox', async () => {
    const wrapper = mount(GeneralTab)
    const input = wrapper.find<HTMLInputElement>(
      'input[type="checkbox"][data-setting="confirm-before-close-tab"]'
    )
    expect(input.exists()).toBe(true)

    settings.confirm_before_close_tab = false
    await nextTick()
    expect(input.element.checked).toBe(false)

    settings.confirm_before_close_tab = true
    await nextTick()
    expect(input.element.checked).toBe(true)
  })

  it('renders the Space-confirm toggle defaulted off with its hint', () => {
    const wrapper = mount(GeneralTab)
    const input = wrapper.find<HTMLInputElement>(
      'input[type="checkbox"][data-setting="space-confirms-dialogs"]'
    )

    expect(input.exists()).toBe(true)
    expect(input.element.checked).toBe(false)
    expect(wrapper.find('[data-hint="space-confirms-dialogs"]').text().trim()).not.toBe('')
  })

  it('persists space_confirms_dialogs when its toggle is enabled', async () => {
    const wrapper = mount(GeneralTab)
    const input = wrapper.find<HTMLInputElement>('[data-setting="space-confirms-dialogs"]')

    await input.setValue(true)
    await flush()

    expect(settings.space_confirms_dialogs).toBe(true)
    const putCall = generalMocks.authFetch.mock.calls.find(
      ([url, init]) => url === '/api/settings' && init?.method === 'PUT'
    )
    expect(putCall).toBeDefined()
    expect(JSON.parse(putCall![1]!.body as string)).toMatchObject({
      space_confirms_dialogs: true,
    })
  })

  it('renders and persists the four workspace badge modes', async () => {
    const wrapper = mount(GeneralTab)
    const control = wrapper.find('[data-setting="workspace-badge-mode"]')

    expect(control.exists()).toBe(true)
    const buttons = control.findAll('button')
    expect(buttons).toHaveLength(4)
    expect(buttons.every((button) => button.text().trim().length > 0)).toBe(true)
    expect(buttons[0].attributes('aria-checked')).toBe('true')

    await buttons[3].trigger('click')
    await flush()

    expect(settings.workspace_badge_mode).toBe('both')
    const putCall = generalMocks.authFetch.mock.calls.find(
      ([url, init]) => url === '/api/settings' && init?.method === 'PUT'
    )
    expect(putCall).toBeDefined()
    expect(JSON.parse(putCall![1]!.body as string)).toMatchObject({
      workspace_badge_mode: 'both',
    })
  })

  it('shows an inline upload_dir error when status validation returns 400', async () => {
    const wrapper = mount(GeneralTab)
    await flush()
    generalMocks.uploadStatus = 400

    const input = wrapper.find<HTMLInputElement>('[data-testid="upload-dir-input"]')
    await input.setValue('/missing-dir')
    await input.trigger('change')
    await flush()

    const error = wrapper.find('[data-testid="upload-dir-error"]')
    expect(error.exists()).toBe(true)
    expect(error.text().trim().length).toBeGreaterThan(0)
    const hintTexts = wrapper.findAll('p.settings-hint').map((hint) => hint.text())
    expect(
      hintTexts.some(
        (text) =>
          text.includes('Upload directory status unavailable') ||
          text.includes('无法获取上传目录状态')
      )
    ).toBe(false)
  })

  it('keeps the neutral upload status hint when status validation returns 500', async () => {
    const wrapper = mount(GeneralTab)
    await flush()
    generalMocks.uploadStatus = 500

    const input = wrapper.find<HTMLInputElement>('[data-testid="upload-dir-input"]')
    await input.setValue('/server-error-dir')
    await input.trigger('change')
    await flush()

    expect(wrapper.find('[data-testid="upload-dir-error"]').exists()).toBe(false)
    const hintTexts = wrapper.findAll('p.settings-hint').map((hint) => hint.text())
    expect(
      hintTexts.some(
        (text) =>
          text.includes('Upload directory status unavailable') ||
          text.includes('无法获取上传目录状态')
      )
    ).toBe(true)
  })

  it('clears a stale upload_dir error when an upload status event succeeds', async () => {
    const wrapper = mount(GeneralTab)
    await flush()
    generalMocks.uploadStatus = 400

    const input = wrapper.find<HTMLInputElement>('[data-testid="upload-dir-input"]')
    await input.setValue('/missing-dir')
    await input.trigger('change')
    await flush()
    expect(wrapper.find('[data-testid="upload-dir-error"]').exists()).toBe(true)

    window.dispatchEvent(
      new CustomEvent('dinotty-upload-status', {
        detail: { managed: true, foreign: false, empty: true },
      })
    )
    await flush()

    expect(wrapper.find('[data-testid="upload-dir-error"]').exists()).toBe(false)
  })

  it('restores the backend default upload directory into the input', async () => {
    generalMocks.defaultDir = '/var/tmp/dinotty'
    const wrapper = mount(GeneralTab)
    await flush()

    await wrapper.find('[data-testid="restore-upload-default"]').trigger('click')
    await flush()

    expect(generalMocks.authFetch).toHaveBeenCalledWith('/api/uploads/default-dir', {
      method: 'GET',
    })
    expect(settings.upload_dir).toBe('/var/tmp/dinotty')
    expect(wrapper.find<HTMLInputElement>('[data-testid="upload-dir-input"]').element.value).toBe(
      '/var/tmp/dinotty'
    )
  })

  it('explains Windows portable risks and keeps autostart off when cancelled', async () => {
    generalMocks.isTauri = true
    generalMocks.tauriInvoke.mockResolvedValue({
      packageKind: 'windowsDesktop',
      canEnable: true,
      canDisable: false,
      state: 'off',
      warnings: ['pathMoveBreaksRegistration'],
    })
    const confirm = vi.fn().mockReturnValue(false)
    // happy-dom does not implement window.confirm; vitest 4 refuses to spy on
    // the missing method, so define it for the duration of the test.
    vi.stubGlobal('confirm', confirm)
    const wrapper = mount(GeneralTab)
    await flush()

    const input = wrapper.find<HTMLInputElement>('[data-setting="autostart"]')
    expect(input.exists()).toBe(true)
    await input.setValue(true)
    await flush()

    expect(confirm).toHaveBeenCalledOnce()
    expect(confirm).toHaveBeenCalledWith(expect.stringMatching(/Windows/i))
    expect(confirm).toHaveBeenCalledWith(expect.stringMatching(/portable|便携版/i))
    expect(confirm).toHaveBeenCalledWith(expect.stringMatching(/fixed|固定/i))
    expect(confirm).toHaveBeenCalledWith(expect.stringMatching(/startup entry|启动项/i))
    expect(input.element.checked).toBe(false)
    expect(generalMocks.tauriInvoke).toHaveBeenCalledTimes(1)
    expect(generalMocks.tauriInvoke).toHaveBeenCalledWith('autostart_status')
  })

  it('explains AppImage portable risks before enabling autostart', async () => {
    generalMocks.isTauri = true
    generalMocks.tauriInvoke.mockResolvedValue({
      packageKind: 'linuxAppImage',
      canEnable: true,
      canDisable: false,
      state: 'off',
      warnings: ['pathMoveBreaksRegistration'],
    })
    const confirm = vi.fn().mockReturnValue(false)
    // happy-dom does not implement window.confirm; vitest 4 refuses to spy on
    // the missing method, so define it for the duration of the test.
    vi.stubGlobal('confirm', confirm)
    const wrapper = mount(GeneralTab)
    await flush()

    await wrapper.find<HTMLInputElement>('[data-setting="autostart"]').setValue(true)
    await flush()

    expect(confirm).toHaveBeenCalledWith(expect.stringMatching(/AppImage/i))
    expect(confirm).toHaveBeenCalledWith(expect.stringMatching(/portable|便携版/i))
    expect(confirm).toHaveBeenCalledWith(expect.stringMatching(/fixed|固定/i))
    expect(confirm).toHaveBeenCalledWith(expect.stringMatching(/startup entry|启动项/i))
    expect(generalMocks.tauriInvoke).toHaveBeenCalledTimes(1)
  })

  it('hides backend-only autostart environment warnings', async () => {
    generalMocks.isTauri = true
    generalMocks.tauriInvoke.mockResolvedValue({
      packageKind: 'linuxAppImage',
      canEnable: true,
      canDisable: false,
      state: 'off',
      warnings: ['desktopEnvironmentDependent', 'systemMaySuppress'],
    })
    const wrapper = mount(GeneralTab)
    await flush()

    const card = wrapper.get('[data-testid="autostart-card"]')
    expect(card.findAll('p.settings-hint')).toHaveLength(1)
    expect(card.text()).not.toContain('desktopEnvironmentDependent')
    expect(card.text()).not.toContain('systemMaySuppress')
    expect(card.text()).not.toContain('AppIndicator')
  })
})

function response(data: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    json: async () => data,
    text: async () => JSON.stringify(data),
  } as Response
}

function infoRequestCount() {
  return generalMocks.authFetch.mock.calls.filter(([url]) => url === '/api/info').length
}

async function flush() {
  await Promise.resolve()
  await Promise.resolve()
  await nextTick()
}
