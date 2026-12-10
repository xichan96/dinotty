import { mount, type VueWrapper } from '@vue/test-utils'
import { defineComponent, nextTick } from 'vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('../composables/workspace/useUpload', () => ({
  formatMB: () => '0.0',
  useUpload: () => ({ uploadFiles: vi.fn(), uploadErrorStatus: vi.fn() }),
}))

vi.mock('vue-toastification', () => ({
  POSITION: { BOTTOM_CENTER: 'bottom-center' },
  useToast: () => ({ error: vi.fn(), success: vi.fn() }),
}))

vi.mock('../composables/keyboard/useHistory', async () => {
  const { ref } = await vi.importActual<typeof import('vue')>('vue')
  return {
    useHistory: () => ({
      suggestions: ref([]),
      fetchSuggestions: vi.fn(),
      fetchDebounced: vi.fn(),
    }),
  }
})

vi.mock('../composables/shared/apiBase', () => ({
  apiUrl: (path: string) => path,
  authFetch: vi.fn(async () => ({ ok: true, json: async () => [] })),
  getApiBase: vi.fn(async () => 'http://127.0.0.1:7681'),
  hasAuthToken: vi.fn(() => false),
  wsUrl: (path: string) => `ws://localhost${path}`,
}))

import MobileKeyboard from '../components/keyboard/MobileKeyboard.vue'
import { normalizeQuickSendThreshold } from '../utils/keyboardEditUtils'
import { settings } from '../composables/settings/useSettings'
import { TerminalInstance, setActivePaneId } from '../composables/terminal/useTerminal'
import { TauriIpcTransport } from '../composables/app/useTransport'
import { createFrozenSendFn, type SendDataFn } from '../utils/frozenSend'
import { makeMobileKeyboardCtx } from './helpers/makeMobileKeyboardCtx'

const MkbKeyStub = defineComponent({
  name: 'MkbKey',
  emits: ['key-press', 'app-action', 'special'],
  template: '<button class="mkb-key-stub" />',
})

let wrapper: VueWrapper | undefined

function mountKeyboard(getSend: () => SendDataFn | null, errorHandler = vi.fn()) {
  const harness = makeMobileKeyboardCtx({
    visible: true,
    sendActive: (data) => Promise.resolve(getSend()?.(data)) as Promise<void>,
  })
  wrapper = mount(MobileKeyboard, {
    props: { ctx: harness.ctx },
    global: {
      config: { errorHandler },
      stubs: {
        SuggestionBar: true,
        MkbRow: true,
        MkbKey: MkbKeyStub,
        HistoryPanel: true,
        FilePickerModal: true,
      },
    },
  })
  return { wrapper, harness }
}

async function enterText(mounted: VueWrapper, text: string) {
  const textarea = mounted.find('textarea')
  await textarea.setValue(text)
  await textarea.trigger('keydown', { key: 'Enter' })
  await Promise.resolve()
}

async function advance(ms: number) {
  await vi.advanceTimersByTimeAsync(ms)
  await nextTick()
}

function deferred<T = void>() {
  let resolve!: (value: T | PromiseLike<T>) => void
  let reject!: (reason?: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

beforeEach(() => {
  vi.useFakeTimers()
  settings.quick_send_threshold = 63
  setActivePaneId(null)
  delete (window as any).__TAURI__
  delete (window as any).__TAURI_INTERNALS__
})

afterEach(() => {
  wrapper?.unmount()
  wrapper = undefined
  setActivePaneId(null)
  delete (window as any).__TAURI__
  delete (window as any).__TAURI_INTERNALS__
  vi.useRealTimers()
})

describe('MobileKeyboard configurable send threshold', () => {
  it('scenario 1: sends short text, waits 50ms, then sends Enter with one captured sender', async () => {
    const send = vi.fn()
    const { wrapper: mounted } = mountKeyboard(() => send)

    await enterText(mounted, '0123456789')
    expect(send).toHaveBeenCalledTimes(1)
    expect(send).toHaveBeenNthCalledWith(1, '0123456789')
    expect((mounted.find('textarea').element as HTMLTextAreaElement).value).toBe('')
    await advance(49)
    expect(send).toHaveBeenCalledTimes(1)
    await advance(1)
    expect(send.mock.calls).toEqual([['0123456789'], ['\r']])
  })

  it('scenario 2: takes the direct branch exactly at N', async () => {
    const send = vi.fn()
    const { wrapper: mounted } = mountKeyboard(() => send)

    await enterText(mounted, 'x'.repeat(63))
    await advance(50)

    expect(send.mock.calls).toEqual([['x'.repeat(63)], ['\r']])
  })

  it('scenario 3: sends text only above N', async () => {
    const send = vi.fn()
    const { wrapper: mounted } = mountKeyboard(() => send)

    await enterText(mounted, 'x'.repeat(64))
    await advance(100)

    expect(send.mock.calls).toEqual([['x'.repeat(64)]])
  })

  it('scenario 4: N=0 sends every non-empty payload as text only', async () => {
    settings.quick_send_threshold = 0
    const send = vi.fn()
    const { wrapper: mounted } = mountKeyboard(() => send)

    await enterText(mounted, 'x')
    await advance(100)

    expect(send.mock.calls).toEqual([['x']])
  })

  it('scenario 5: empty text sends one bare Enter', async () => {
    const send = vi.fn()
    const { wrapper: mounted } = mountKeyboard(() => send)

    await mounted.find('textarea').trigger('keydown', { key: 'Enter' })
    await advance(100)

    expect(send.mock.calls).toEqual([['\r']])
  })

  it('scenario 6: N=5000 directly sends a 200-character payload', async () => {
    settings.quick_send_threshold = 5000
    const send = vi.fn()
    const { wrapper: mounted } = mountKeyboard(() => send)
    const text = '中'.repeat(200)

    await enterText(mounted, text)
    await advance(50)

    expect(send.mock.calls).toEqual([[text], ['\r']])
  })

  it('scenario 7: integer-normalizes the UI value into 0..5000', () => {
    expect(normalizeQuickSendThreshold(-1)).toBe(0)
    expect(normalizeQuickSendThreshold(63.9)).toBe(63)
    expect(normalizeQuickSendThreshold(99999)).toBe(5000)
    expect(normalizeQuickSendThreshold(Number.NaN)).toBe(63)
  })

  it('scenario 8: ignores composition sends without deferral and rejects NUL/ESC payloads', async () => {
    const send = vi.fn()
    const { wrapper: mounted } = mountKeyboard(() => send)
    const textarea = mounted.find('textarea')

    await textarea.setValue('composing')
    await textarea.trigger('compositionstart')
    await textarea.trigger('keydown', { key: 'Enter' })
    await textarea.trigger('compositionend')
    await advance(100)
    expect(send).not.toHaveBeenCalled()
    expect((textarea.element as HTMLTextAreaElement).value).toBe('composing')

    await textarea.setValue('bad\0payload')
    await textarea.trigger('keydown', { key: 'Enter' })
    await textarea.setValue('bad\x1bpayload')
    await textarea.trigger('keydown', { key: 'Enter' })
    expect(send).not.toHaveBeenCalled()
    expect((textarea.element as HTMLTextAreaElement).value).toBe('bad\x1bpayload')
  })

  it('scenario 9: a pane switch during the window drops Enter without cross-pane submission', async () => {
    const p1Send = vi.fn()
    const p2Send = vi.fn()
    let currentSend: SendDataFn = p1Send
    const { wrapper: mounted, harness } = mountKeyboard(() => currentSend)

    await enterText(mounted, 'pane-pinned')
    await advance(20)
    currentSend = p2Send
    harness.activePaneId.value = 'p2'
    await nextTick()
    await advance(30)

    expect(p1Send.mock.calls).toEqual([['pane-pinned']])
    expect(p2Send).not.toHaveBeenCalled()

    await enterText(mounted, 'new-pane')
    await advance(50)
    expect(p2Send.mock.calls).toEqual([['new-pane'], ['\r']])
  })

  it('scenario 10: applies the length threshold to multiline text', async () => {
    const text = 'one\ntwo'
    settings.quick_send_threshold = text.length
    const send = vi.fn()
    const { wrapper: mounted } = mountKeyboard(() => send)

    await enterText(mounted, text)
    await advance(50)

    expect(send.mock.calls).toEqual([[text], ['\r']])

    settings.quick_send_threshold = text.length - 1
    await enterText(mounted, text)
    await advance(100)

    expect(send.mock.calls).toEqual([[text], ['\r'], [text]])
  })

  it('scenario 11: unmount invalidates the pending Enter generation', async () => {
    const send = vi.fn()
    const { wrapper: mounted } = mountKeyboard(() => send)

    await enterText(mounted, 'unmount')
    await advance(20)
    mounted.unmount()
    wrapper = undefined
    await advance(30)

    expect(send.mock.calls).toEqual([['unmount']])
  })

  it('scenario 12: a broadcast toggle cannot change the frozen recipient set', async () => {
    let broadcastMode = false
    const primary = vi.fn()
    const secondary = vi.fn()
    const frozenSend = createFrozenSendFn(broadcastMode ? [primary, secondary] : [primary])
    const { wrapper: mounted } = mountKeyboard(() => frozenSend)

    await enterText(mounted, 'frozen')
    await advance(20)
    broadcastMode = true
    await advance(30)

    expect(primary.mock.calls).toEqual([['frozen'], ['\r']])
    expect(secondary).not.toHaveBeenCalled()
  })

  it('scenario 13: drops toolbar quick-key and app-action taps while the send lock is held', async () => {
    const send = vi.fn()
    const { wrapper: mounted, harness } = mountKeyboard(() => send)

    await enterText(mounted, 'locked')
    await advance(20)
    const key = mounted.findAllComponents(MkbKeyStub)[0]
    key.vm.$emit('key-press', 'x')
    key.vm.$emit('app-action', 'term.newline', {})
    await nextTick()
    await advance(30)

    expect(send.mock.calls).toEqual([['locked'], ['\r']])
    expect(harness.onHostEvent).not.toHaveBeenCalledWith('app-action', expect.anything())
  })

  it('scenario 14: a synchronous text-leg throw retains text and releases the lock', async () => {
    const errorHandler = vi.fn()
    const send = vi.fn().mockImplementationOnce(() => {
      throw new Error('sync send failed')
    })
    const { wrapper: mounted } = mountKeyboard(() => send, errorHandler)

    await enterText(mounted, 'retry')
    await nextTick()
    expect((mounted.find('textarea').element as HTMLTextAreaElement).value).toBe('retry')
    await mounted.find('textarea').trigger('keydown', { key: 'Enter' })
    await advance(50)

    // Sync throw retains text, releases the lock, and a follow-up send works
    // (['retry'] retried, then '\r' — no error surfaced to Vue's errorHandler).
    expect(send.mock.calls).toEqual([['retry'], ['retry'], ['\r']])
    expect(errorHandler).not.toHaveBeenCalled()
  })

  it('scenario 15: an asynchronous native text-leg rejection skips bare Enter', async () => {
    const textLeg = deferred<void>()
    const errorHandler = vi.fn()
    const send = vi.fn().mockReturnValueOnce(textLeg.promise)
    const { wrapper: mounted } = mountKeyboard(() => send, errorHandler)

    await enterText(mounted, 'reject')
    textLeg.reject(new Error('native reject'))
    await Promise.resolve()
    await nextTick()
    await advance(100)

    // '\r' leg skipped, no error surfaced to Vue's errorHandler.
    expect(send.mock.calls).toEqual([['reject']])
    expect(errorHandler).not.toHaveBeenCalled()

    // Lock released: a follow-up send works.
    await enterText(mounted, 'again')
    await advance(50)
    expect(send.mock.calls).toEqual([['reject'], ['again'], ['\r']])
  })

  it('scenario 16: forwards the real invoke promise through transport, terminal, App closure, and keyboard', async () => {
    const textLeg = deferred<void>()
    const ptyWrites: string[] = []
    const invoke = vi.fn((cmd: string, args: Record<string, unknown>) => {
      if (cmd === 'pty_write') {
        ptyWrites.push(args.data as string)
        return ptyWrites.length === 1 ? textLeg.promise : Promise.resolve()
      }
      return Promise.resolve('zsh')
    })
    ;(window as any).__TAURI__ = {
      core: { invoke },
      event: { listen: vi.fn(async () => () => {}) },
    }
    const transport = new TauriIpcTransport('p1')
    const terminal = new TerminalInstance('p1')
    ;(terminal as any).conn.transport = transport
    setActivePaneId('p1')
    const appSendClosure = createFrozenSendFn([(data) => terminal.sendData(data)])
    const { wrapper: mounted } = mountKeyboard(() => appSendClosure)

    await enterText(mounted, 'native')
    await advance(100)
    expect(ptyWrites).toEqual(['native'])

    textLeg.resolve()
    await Promise.resolve()
    await advance(49)
    expect(ptyWrites).toEqual(['native'])
    await advance(1)
    expect(ptyWrites).toEqual(['native', '\r'])

    transport.disconnect()
  })

  it('scenario 17: a pane switch while the text leg is pending cancels Enter and unlocks the new pane', async () => {
    const textLeg = deferred<void>()
    const p1Send = vi.fn((data: string) => (data === 'pending-pane' ? textLeg.promise : undefined))
    const p2Send = vi.fn()
    let currentSend: SendDataFn = p1Send
    const { wrapper: mounted, harness } = mountKeyboard(() => currentSend)

    await enterText(mounted, 'pending-pane')
    currentSend = p2Send
    harness.activePaneId.value = 'p2'
    await nextTick()
    await enterText(mounted, 'new-pane')

    textLeg.resolve()
    await Promise.resolve()
    await advance(50)

    expect(p1Send.mock.calls).toEqual([['pending-pane']])
    expect(p2Send.mock.calls).toEqual([['new-pane'], ['\r']])
  })

  it('scenario 18: stale completion cannot unlock a new pane send', async () => {
    const p1Send = vi.fn()
    const p2Send = vi.fn()
    let currentSend: SendDataFn = p1Send
    const { wrapper: mounted, harness } = mountKeyboard(() => currentSend)

    await enterText(mounted, 'old-pane')
    await advance(20)
    currentSend = p2Send
    harness.activePaneId.value = 'p2'
    await nextTick()
    await enterText(mounted, 'new-pane')

    await advance(30)
    const key = mounted.findAllComponents(MkbKeyStub)[0]
    key.vm.$emit('key-press', 'x')
    key.vm.$emit('app-action', 'term.newline', {})
    await nextTick()

    expect(p1Send.mock.calls).toEqual([['old-pane']])
    expect(p2Send.mock.calls).toEqual([['new-pane']])
    expect(harness.onHostEvent).not.toHaveBeenCalledWith('app-action', expect.anything())

    await advance(20)
    expect(p2Send.mock.calls).toEqual([['new-pane'], ['\r']])
  })
})
