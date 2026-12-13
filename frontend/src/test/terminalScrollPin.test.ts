import { describe, expect, it, vi } from 'vitest'
import { installScrollPin, type ScrollPinTarget } from '../composables/terminal/terminalScrollPin'

function setup(viewportY = 0, baseY = 0) {
  const buffer = { active: { viewportY, baseY } }
  let scrollHandler: ((position: number) => void) | null = null
  const xterm = {
    buffer,
    onScroll: vi.fn((handler: (position: number) => void) => {
      scrollHandler = handler
      return { dispose: vi.fn() }
    }),
  } as any
  const pump: ScrollPinTarget = { pin: vi.fn(), unpin: vi.fn() }
  installScrollPin(xterm, pump)
  return {
    buffer,
    pump,
    fireScroll(nextViewportY: number, nextBaseY: number) {
      buffer.active.viewportY = nextViewportY
      buffer.active.baseY = nextBaseY
      scrollHandler?.(nextViewportY)
    },
  }
}

describe('installScrollPin', () => {
  it('un-pins when the viewport moves above the tail', () => {
    const { pump, fireScroll } = setup(40, 40)

    fireScroll(10, 40)

    expect(pump.unpin).toHaveBeenCalledTimes(1)
    expect(pump.pin).not.toHaveBeenCalled()
  })

  it('re-pins when the viewport returns to the tail', () => {
    const { pump, fireScroll } = setup(10, 40)

    fireScroll(40, 40)

    expect(pump.pin).toHaveBeenCalledTimes(1)
    expect(pump.unpin).not.toHaveBeenCalled()
  })

  it('pins while writes keep following the tail', () => {
    const { pump, fireScroll } = setup(40, 40)

    fireScroll(41, 41)
    fireScroll(42, 42)

    expect(pump.pin).toHaveBeenCalledTimes(2)
    expect(pump.unpin).not.toHaveBeenCalled()
  })
})
