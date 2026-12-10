import type { Terminal as XTerm } from '@xterm/xterm'

/** Bottom-follow flag owned by the terminal write pump. */
export interface ScrollPinTarget {
  pin(): void
  unpin(): void
}

/**
 * Drive the write pump's bottom-follow flag from the buffer scroll position.
 *
 * xterm 6 moved normal-buffer wheel scrolling into an internal
 * `SmoothScrollableElement` that calls `stopPropagation()` when it consumes a
 * wheel event, so `attachCustomWheelEventHandler` (registered on `.xterm`)
 * never observes a scroll-up in the normal buffer. `onScroll` is the
 * version-independent convergence point: wheel, scrollbar drag, keyboard,
 * touch and programmatic scrolls all end in the buffer's scroll position.
 *
 * Pin only at the tail; un-pin as soon as the viewport is above it. Inertia
 * ticks at the bottom move nothing and fire no scroll event, so they cannot
 * detach the viewport from the live tail (issue #268).
 */
export function installScrollPin(xterm: XTerm, pump: ScrollPinTarget): { dispose(): void } {
  return xterm.onScroll(() => {
    const buffer = xterm.buffer.active
    if (buffer.viewportY < buffer.baseY) pump.unpin()
    else pump.pin()
  })
}
