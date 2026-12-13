import { describe, expect, it, vi } from 'vitest'
import { ref, shallowRef } from 'vue'
import { useScrollbarState } from '../useScrollbarState'
import type { ScrollPositionHandle } from '../useScrollPosition'

function setup(options: { isAltScreen?: boolean; length?: number } = {}) {
  const state = {
    viewportY: 40,
    baseY: 100,
    length: options.length ?? 124,
    rows: 24,
    atBottom: false,
    isAltScreen: options.isAltScreen ?? false,
  }
  const scrollPos = shallowRef<ScrollPositionHandle | null>({
    state,
    kick: vi.fn(),
    dispose: vi.fn(),
  } as any)
  const track = document.createElement('div')
  track.getBoundingClientRect = () => ({ top: 0, height: 400 }) as DOMRect
  const thumb = document.createElement('div')
  thumb.getBoundingClientRect = () => ({ height: 80 }) as DOMRect
  const onScrollToLine = vi.fn()
  const scrollbar = useScrollbarState({
    scrollPos,
    scrollbarTrackRef: ref(track),
    scrollbarThumbRef: ref(thumb),
    settings: { text: { scrollbar_width: 8 } } as any,
    onScrollToLine,
  })
  return { scrollbar, onScrollToLine }
}

describe('useScrollbarState', () => {
  it('shows the scrollbar on every platform when there is scrollback', () => {
    expect(setup().scrollbar.showScrollbar.value).toBe(true)
    expect(setup({ length: 24 }).scrollbar.showScrollbar.value).toBe(false)
    expect(setup({ isAltScreen: true }).scrollbar.showScrollbar.value).toBe(false)
  })

  it('drags with the mouse outside touch devices', () => {
    const { scrollbar, onScrollToLine } = setup()

    scrollbar.onScrollbarMouseDown({ clientY: 240 } as MouseEvent)
    expect(onScrollToLine).toHaveBeenLastCalledWith(63)

    window.dispatchEvent(new MouseEvent('mousemove', { clientY: 80 }))
    expect(onScrollToLine).toHaveBeenLastCalledWith(13)

    window.dispatchEvent(new MouseEvent('mouseup'))
    window.dispatchEvent(new MouseEvent('mousemove', { clientY: 400 }))
    expect(onScrollToLine).toHaveBeenCalledTimes(2)
    scrollbar.dispose()
  })
})
