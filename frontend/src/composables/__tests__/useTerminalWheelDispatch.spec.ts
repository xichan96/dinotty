import { describe, expect, it, vi } from 'vitest'
import { createTerminalWheel, type WheelHost } from '../terminal/useTerminalWheel'

interface FakeOptions {
  type?: 'normal' | 'alternate'
  mouseMode?: boolean
  rowHeight?: number
}

function setup(options: FakeOptions = {}) {
  const active = {
    viewportY: 40,
    baseY: 40,
    type: options.type ?? 'normal',
  }
  const element = document.createElement('div')
  const dispatched: WheelEvent[] = []
  element.addEventListener('wheel', (e) => dispatched.push(e as WheelEvent))
  const xterm = {
    buffer: { active },
    element,
    scrollLines: vi.fn(),
    _core: {
      _renderService: {
        dimensions: { css: { cell: { height: options.rowHeight ?? 20 } } },
      },
    },
  } as any
  const host: WheelHost = {
    getXterm: () => xterm,
    isMouseModeEnabled: () => options.mouseMode ?? false,
    getWritePinnedToBottom: () => true,
    setWritePinnedToBottom: vi.fn(),
  }
  return { wheel: createTerminalWheel(host), xterm, dispatched }
}

describe('sendWheelEvent on xterm 6', () => {
  it('scrolls the normal buffer through the public API', () => {
    const { wheel, xterm, dispatched } = setup()

    wheel.sendWheelEvent(-40, 0, 0)

    expect(xterm.scrollLines).toHaveBeenCalledWith(-2)
    expect(dispatched).toHaveLength(0)
  })

  it('carries sub-row deltas so touch momentum is not dropped', () => {
    const { wheel, xterm } = setup()

    wheel.sendWheelEvent(-10, 0, 0)
    expect(xterm.scrollLines).not.toHaveBeenCalled()

    wheel.sendWheelEvent(-10, 0, 0)
    expect(xterm.scrollLines).toHaveBeenCalledWith(-1)
  })

  it('treats line-mode deltas as rows', () => {
    const { wheel, xterm } = setup()

    wheel.sendWheelEvent(-3, 0, 0, 1)

    expect(xterm.scrollLines).toHaveBeenCalledWith(-3)
  })

  it('keeps synthetic wheel events for mouse reporting', () => {
    const { wheel, xterm, dispatched } = setup({ mouseMode: true })

    wheel.sendWheelEvent(-40, 0, 0)

    expect(xterm.scrollLines).not.toHaveBeenCalled()
    expect(dispatched).toHaveLength(1)
    expect(dispatched[0].deltaY).toBe(-40)
  })

  it('keeps synthetic wheel events for the alternate screen', () => {
    const { wheel, xterm, dispatched } = setup({ type: 'alternate' })

    wheel.sendWheelEvent(-40, 0, 0)

    expect(xterm.scrollLines).not.toHaveBeenCalled()
    expect(dispatched).toHaveLength(1)
  })

  it('falls back to a synthetic wheel when the cell height is unavailable', () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const { wheel, xterm, dispatched } = setup({ rowHeight: 0 })

    wheel.sendWheelEvent(-40, 0, 0)

    expect(xterm.scrollLines).not.toHaveBeenCalled()
    expect(dispatched).toHaveLength(1)
    warn.mockRestore()
  })
})
