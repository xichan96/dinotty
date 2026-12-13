import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { authFetch, store } = vi.hoisted(() => ({
  authFetch: vi.fn(),
  store: { available: true, activePaneId: null as string | null },
}))

vi.mock('../../composables/shared/apiBase', () => ({
  authFetch,
  hubApiUrl: (path: string) => path,
}))

vi.mock('../../stores/sessionStore', () => ({
  useSessionStore: () => {
    if (!store.available) throw new Error('there was no active Pinia')
    return { activePaneId: store.activePaneId }
  },
}))

/** A fresh copy of the module, with nothing queued and nothing sent yet. */
async function load() {
  vi.resetModules()
  return import('../errorReport')
}

/** What stops the listeners of the module under test, so that they do not outlive it. */
let stop: (() => void) | undefined

function sent(): Array<{ errors: Array<Record<string, string>> }> {
  return authFetch.mock.calls.map(([, init]) => JSON.parse(init?.body as string))
}

describe('errorReport', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    authFetch.mockReset()
    authFetch.mockResolvedValue(new Response(null, { status: 204 }))
    store.available = true
    store.activePaneId = null
    vi.spyOn(console, 'error').mockImplementation(() => {})
  })

  afterEach(() => {
    stop?.()
    stop = undefined
    vi.useRealTimers()
    vi.restoreAllMocks()
  })

  it('writes every report to the console, and nothing else', async () => {
    const { reportFrontendError } = await load()
    reportFrontendError({ source: 'vue', message: 'it broke', stack: 'at a', where: 'Pane (render)', pane: '' })
    expect(console.error).toHaveBeenCalledWith('[dinotty] vue error in Pane (render): it broke', 'at a')
    expect(authFetch).not.toHaveBeenCalled()
  })

  it('sends what piled up in one request after a pause', async () => {
    const { reportFrontendError } = await load()
    reportFrontendError({ source: 'vue', message: 'first', stack: 'at a', where: 'TerminalPane (render function)', pane: 'pane-1' })
    reportFrontendError({ source: 'promise', message: 'later', stack: '', where: 'a promise nobody settled', pane: 'pane-1' })
    await vi.advanceTimersByTimeAsync(4999)
    expect(authFetch).not.toHaveBeenCalled()

    await vi.advanceTimersByTimeAsync(1)
    expect(authFetch).toHaveBeenCalledTimes(1)
    const [url, init] = authFetch.mock.calls[0] as [string, RequestInit]
    expect(url).toBe('/api/log/client')
    expect(init.method).toBe('POST')
    expect(sent()).toEqual([
      {
        errors: [
          { source: 'vue', message: 'first', stack: 'at a', where: 'TerminalPane (render function)', pane: 'pane-1' },
          { source: 'promise', message: 'later', stack: '', where: 'a promise nobody settled', pane: 'pane-1' },
        ],
      },
    ])
  })

  it('sends ten at a time', async () => {
    const { reportFrontendError } = await load()
    for (let i = 0; i < 23; i++) {
      reportFrontendError({ source: 'window', message: `error ${i}`, stack: '', where: '', pane: '' })
    }
    await vi.advanceTimersByTimeAsync(5000)
    expect(sent().map((report) => report.errors.length)).toEqual([10])

    await vi.advanceTimersByTimeAsync(5000)
    expect(sent().map((report) => report.errors.length)).toEqual([10, 10])

    await vi.advanceTimersByTimeAsync(5000)
    expect(sent().map((report) => report.errors.length)).toEqual([10, 10, 3])
  })

  it('cuts a report down to what the server takes', async () => {
    const { reportFrontendError } = await load()
    reportFrontendError({
      source: 'window',
      message: 'x'.repeat(1000),
      stack: 'y'.repeat(5000),
      where: 'z'.repeat(1000),
      pane: 'p'.repeat(1000),
    })
    await vi.advanceTimersByTimeAsync(5000)
    const [error] = sent()[0].errors
    expect(error.message).toHaveLength(513)
    expect(error.stack).toHaveLength(2049)
    expect(error.where).toHaveLength(201)
    expect(error.pane).toHaveLength(201)
  })

  it('stops after what a page may send in an hour', async () => {
    const { reportFrontendError } = await load()
    for (let i = 0; i < 150; i++) {
      reportFrontendError({ source: 'window', message: `error ${i}`, stack: '', where: '', pane: '' })
    }
    await vi.advanceTimersByTimeAsync(60_000)
    expect(sent().flatMap((report) => report.errors)).toHaveLength(60)
  })

  it('goes on after a hub that could not be reached', async () => {
    const { reportFrontendError } = await load()
    authFetch.mockRejectedValueOnce(new TypeError('Failed to fetch'))
    reportFrontendError({ source: 'window', message: 'first', stack: '', where: '', pane: '' })
    await vi.advanceTimersByTimeAsync(5000)
    reportFrontendError({ source: 'window', message: 'second', stack: '', where: '', pane: '' })
    await vi.advanceTimersByTimeAsync(5000)
    // The first report was lost with the request; the second still went out.
    expect(sent().map((report) => report.errors.map((error) => error.message))).toEqual([
      ['first'],
      ['second'],
    ])
  })

  it('stops asking a hub that has no use for reports', async () => {
    const { reportFrontendError } = await load()
    authFetch.mockResolvedValueOnce(new Response(null, { status: 404 }))
    reportFrontendError({ source: 'window', message: 'first', stack: '', where: '', pane: '' })
    await vi.advanceTimersByTimeAsync(5000)
    reportFrontendError({ source: 'window', message: 'second', stack: '', where: '', pane: '' })
    await vi.advanceTimersByTimeAsync(5000)
    expect(authFetch).toHaveBeenCalledTimes(1)
    expect(console.error).toHaveBeenCalledTimes(2)
  })

  it('installs once, and stops when asked', async () => {
    const { installErrorReporting } = await load()
    stop = installErrorReporting()
    // A second call adds no second listener.
    installErrorReporting()
    window.dispatchEvent(new ErrorEvent('error', { message: 'twice' }))
    stop()
    // Nothing is caught while it is stopped.
    window.dispatchEvent(new ErrorEvent('error', { message: 'lost' }))
    stop = installErrorReporting()
    window.dispatchEvent(new ErrorEvent('error', { message: 'once' }))
    await vi.advanceTimersByTimeAsync(5000)
    expect(sent().flatMap((report) => report.errors.map((error) => error.message))).toEqual([
      'twice',
      'once',
    ])
  })

  it('sends what is queued when the page goes away', async () => {
    const { installErrorReporting, reportFrontendError } = await load()
    stop = installErrorReporting()
    reportFrontendError({ source: 'window', message: 'on my way out', stack: '', where: '', pane: '' })
    await window.dispatchEvent(new Event('pagehide'))
    await vi.advanceTimersByTimeAsync(0)
    expect(sent().flatMap((report) => report.errors.map((error) => error.message))).toEqual(['on my way out'])
  })

  it('reports what escapes to the window, with where it happened', async () => {
    const { installErrorReporting } = await load()
    stop = installErrorReporting()
    store.activePaneId = 'pane-7'
    const error = new Error('out of bounds')
    window.dispatchEvent(
      new ErrorEvent('error', {
        error,
        message: 'out of bounds',
        filename: 'http://127.0.0.1:8999/assets/Pane-abc.js',
        lineno: 3,
        colno: 7,
      }),
    )
    // A resource that fails to load is not an exception, and is not reported.
    const resource = new Event('error')
    Object.defineProperty(resource, 'target', { value: document.createElement('img') })
    window.dispatchEvent(resource)

    await vi.advanceTimersByTimeAsync(5000)
    expect(sent()).toEqual([
      {
        errors: [
          {
            source: 'window',
            message: 'out of bounds',
            stack: error.stack,
            where: '/assets/Pane-abc.js:3:7',
            pane: 'pane-7',
          },
        ],
      },
    ])
  })

  it('reports a promise nobody settled, as what it was', async () => {
    const { installErrorReporting } = await load()
    stop = installErrorReporting()
    const rejected = new Event('unhandledrejection') as PromiseRejectionEvent
    Object.defineProperty(rejected, 'promise', { value: Promise.resolve() })
    Object.defineProperty(rejected, 'reason', { value: 'not a number' })
    window.dispatchEvent(rejected)

    await vi.advanceTimersByTimeAsync(5000)
    expect(sent()[0].errors[0]).toMatchObject({ source: 'promise', message: 'not a number' })
  })

  it('names the component and what it was doing', async () => {
    const { reportVueError } = await load()
    const instance = { $options: { __name: 'TerminalPane' } } as never
    reportVueError(new Error('clicked too hard'), instance, 'native event handler')
    reportVueError(new Error('elsewhere'), null, 'render function')
    await vi.advanceTimersByTimeAsync(5000)
    expect(sent()[0].errors.map((error) => error.where)).toEqual([
      'TerminalPane (native event handler)',
      'an unnamed component (render function)',
    ])
  })

  it('carries the active pane, and goes without one before the stores exist', async () => {
    const { reportVueError } = await load()
    store.activePaneId = 'pane-7'
    reportVueError(new Error('in a pane'), null, 'watcher callback')
    store.available = false
    reportVueError(new Error('before the stores'), null, 'setup function')
    await vi.advanceTimersByTimeAsync(5000)
    expect(sent()[0].errors.map((error) => [error.message, error.pane])).toEqual([
      ['in a pane', 'pane-7'],
      ['before the stores', ''],
    ])
  })
})
