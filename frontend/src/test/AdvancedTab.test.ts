import { describe, it, expect, beforeEach, vi } from 'vitest'

const advancedMocks = vi.hoisted(() => ({
  authFetch: vi.fn(),
  uploadStatus: 200,
  defaultDir: '/tmp/dinotty',
}))

vi.mock('../composables/shared/apiBase', () => ({
  apiUrl: (path: string) => path,
  authFetch: advancedMocks.authFetch,
  getAuthToken: () => '',
  setAuthToken: () => {},
  getApiBase: async () => 'http://127.0.0.1:7681',
  fetchServerToken: async () => '',
  hasAuthToken: () => true,
}))

vi.mock('../composables/app/useTransport', () => ({
  isTauri: () => false,
  tauriInvoke: vi.fn(),
}))

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))

vi.mock('qrcode', () => ({
  default: { toCanvas: vi.fn() },
  toCanvas: vi.fn(),
}))

vi.mock('../utils/clipboard', () => ({
  copyToClipboard: vi.fn(async () => true),
}))

vi.mock('../composables/ui/useConfirm', () => ({
  uiConfirm: (message: string) => window.confirm(message),
}))

import { flushPromises, mount } from '@vue/test-utils'
import { nextTick } from 'vue'
import { createPinia, setActivePinia } from 'pinia'
import AdvancedTab from '../components/settings/AdvancedTab.vue'
import {
  __resetSettingsLoadStateForTest,
  loadSettings,
  settings,
} from '../composables/settings/useSettings'

function response(data: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    json: async () => data,
    text: async () => JSON.stringify(data),
  } as Response
}

function infoRequestCount() {
  return advancedMocks.authFetch.mock.calls.filter(([url]) => url === '/api/info').length
}

async function flush() {
  await Promise.resolve()
  await Promise.resolve()
  await nextTick()
}

describe('AdvancedTab', () => {
  beforeEach(async () => {
    setActivePinia(createPinia())
    settings.upload_dir = ''
    advancedMocks.uploadStatus = 200
    advancedMocks.defaultDir = '/tmp/dinotty'
    advancedMocks.authFetch.mockReset()
    advancedMocks.authFetch.mockImplementation(async (url: string, init?: RequestInit) => {
      if (url === '/api/uploads/default-dir') {
        return response({ default_dir: advancedMocks.defaultDir })
      }
      if (url === '/api/uploads') {
        return response(
          { saved: [], managed: true, foreign: false, empty: true },
          advancedMocks.uploadStatus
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

  it('refreshes the access URL whenever the Advanced tab becomes visible', async () => {
    const wrapper = mount(AdvancedTab, { props: { visible: false } })

    expect(infoRequestCount()).toBe(0)

    await wrapper.setProps({ visible: true })
    await flushPromises()
    expect(infoRequestCount()).toBe(1)

    await wrapper.setProps({ visible: false })
    await wrapper.setProps({ visible: true })
    await flushPromises()
    expect(infoRequestCount()).toBe(2)
  })

  it('shows an inline upload_dir error when status validation returns 400', async () => {
    const wrapper = mount(AdvancedTab)
    await flush()
    advancedMocks.uploadStatus = 400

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
    const wrapper = mount(AdvancedTab)
    await flush()
    advancedMocks.uploadStatus = 500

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
    const wrapper = mount(AdvancedTab)
    await flush()
    advancedMocks.uploadStatus = 400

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
    advancedMocks.defaultDir = '/var/tmp/dinotty'
    const wrapper = mount(AdvancedTab)
    await flush()

    await wrapper.find('[data-testid="restore-upload-default"]').trigger('click')
    await flush()

    expect(advancedMocks.authFetch).toHaveBeenCalledWith('/api/uploads/default-dir', {
      method: 'GET',
    })
    expect(settings.upload_dir).toBe('/var/tmp/dinotty')
    expect(wrapper.find<HTMLInputElement>('[data-testid="upload-dir-input"]').element.value).toBe(
      '/var/tmp/dinotty'
    )
  })
})
