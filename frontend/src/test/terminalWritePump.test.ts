import { beforeEach, describe, expect, it, vi } from 'vitest'
import { TerminalWritePump, type WritePumpHost } from '../composables/terminal/terminalWritePump'

function setup(overrides: Partial<WritePumpHost> = {}) {
  const written: string[] = []
  const frames: Array<() => void> = []
  const host: WritePumpHost = {
    write: (data, done) => {
      written.push(data)
      done()
    },
    canWrite: () => true,
    atBottom: () => true,
    scrollToBottom: vi.fn(),
    requestFrame: (cb) => frames.push(cb),
    markOp: vi.fn(),
    ...overrides,
  }
  return { pump: new TerminalWritePump(host), written, frames, host }
}

describe('TerminalWritePump', () => {
  beforeEach(() => {
    vi.useRealTimers()
  })

  it('writes queued chunks in order', () => {
    const { pump, written } = setup()
    pump.enqueue('a')
    pump.enqueue('b')
    expect(written).toEqual(['a', 'b'])
  })

  it('does nothing when the host cannot write', () => {
    const { pump, written } = setup({ canWrite: () => false })
    pump.enqueue('a')
    expect(written).toEqual([])
  })

  it('collapses the queue once it exceeds the depth cap', () => {
    let resolve: (() => void) | null = null
    const written: string[] = []
    const { pump } = setup({
      write: (data, done) => {
        written.push(data)
        resolve = done
      },
    })
    pump.enqueue('first')
    // First write is in flight; queue the rest without completing it.
    for (let i = 0; i < 70; i++) pump.enqueue(`c${i}`)
    expect(pump.queuedChunks).toBeLessThan(70)
    resolve!()
  })

  it('yields between batches and keeps following the tail when pinned', () => {
    const dones: Array<() => void> = []
    const frames: Array<() => void> = []
    const scroll = vi.fn()
    const { pump } = setup({
      write: (data, done) => {
        dones.push(done)
      },
      requestFrame: (cb) => frames.push(cb),
      scrollToBottom: scroll,
    })
    pump.enqueue('a')
    for (let i = 0; i < 4; i++) pump.enqueue(`x${i}`)

    while (dones.length > 0) dones.shift()!()
    expect(frames.length).toBeGreaterThan(0)
    frames.shift()!()
    expect(scroll).toHaveBeenCalled()
  })

  it('does not scroll when the user un-pinned the viewport', () => {
    const scroll = vi.fn()
    const { pump } = setup({ scrollToBottom: scroll, atBottom: () => false })
    pump.unpin()
    pump.enqueue('a')
    expect(scroll).not.toHaveBeenCalled()
    expect(pump.pinnedToBottom).toBe(false)
  })

  it('re-pins when an un-pinned viewport is back at the bottom', () => {
    const { pump } = setup({ atBottom: () => true })
    pump.unpin()
    pump.enqueue('a')
    expect(pump.pinnedToBottom).toBe(true)
  })

  it('force-advances a write whose callback is lost', () => {
    vi.useFakeTimers()
    const written: string[] = []
    const { pump } = setup({
      write: (data) => {
        written.push(data)
        // Never call done.
      },
    })
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    pump.enqueue('stuck')
    vi.advanceTimersByTime(1000)
    expect(pump.watchdogFires).toBe(1)
    expect(warn).toHaveBeenCalled()
    warn.mockRestore()
  })

  it('reset drops queued output and stops the watchdog', () => {
    vi.useFakeTimers()
    const { pump } = setup({ write: () => {} })
    pump.enqueue('stuck')
    pump.reset()
    expect(pump.queuedChunks).toBe(0)
    vi.advanceTimersByTime(5000)
    expect(pump.watchdogFires).toBe(0)
  })
})
