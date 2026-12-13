// Sidebar width dragging for the vertical tab bar.
//
// The pointer handlers live here so TabBar's script keeps to tab state; the
// placement composable owns the bounds and persistence, this only translates
// pointer positions into widths and manages the drag lifecycle.
import { ref, type Ref } from 'vue'
import { SIDEBAR_WIDTH_DEFAULT } from './useTabPlacement'

export interface SidebarResizeOptions {
  /** The resizer only exists when the bar is docked to a side. */
  isVertical: Ref<boolean>
  /** Which viewport edge the bar is docked to; `right` mirrors the delta. */
  getMode: () => string
  setWidth: (width: number) => void
  /** Called when a drag ends (lets the caller re-measure fades). */
  onSettled?: () => void
}

function pointerX(e: MouseEvent | TouchEvent): number | null {
  if ('touches' in e) return e.touches[0]?.clientX ?? null
  return e.clientX
}

export function useSidebarResize(options: SidebarResizeOptions) {
  const resizing = ref(false)
  let stopResize: (() => void) | null = null

  /**
   * Drives the width live while dragging. The width is measured from the
   * viewport edge the bar is docked to, so `right` placement mirrors the
   * delta. Clamping lives in the placement composable, so a stored value and
   * a dragged one settle on the same bounds.
   */
  function start(e: MouseEvent | TouchEvent) {
    if (!options.isVertical.value || resizing.value) return
    const bar = (e.currentTarget as HTMLElement | null)?.closest('#tab-bar') as HTMLElement | null
    if (!bar) return

    const isTouch = 'touches' in e
    const dockRight = options.getMode() === 'right'
    resizing.value = true

    // A full-screen overlay keeps the pointer stream from being stolen by the
    // terminal or a plugin iframe mid-drag.
    const overlay = isTouch
      ? null
      : (() => {
          const d = document.createElement('div')
          d.style.cssText = 'position:fixed;inset:0;z-index:9999;cursor:col-resize;'
          document.body.appendChild(d)
          return d
        })()

    const onMove = (ev: MouseEvent | TouchEvent) => {
      if ('touches' in ev) ev.preventDefault()
      const x = pointerX(ev)
      if (x === null) return
      const rect = bar.getBoundingClientRect()
      options.setWidth(dockRight ? rect.right - x : x - rect.left)
    }

    const moveEvent = isTouch ? 'touchmove' : 'mousemove'
    const endEvent = isTouch ? 'touchend' : 'mouseup'

    const onEnd = () => {
      if (!resizing.value) return
      resizing.value = false
      overlay?.remove()
      window.removeEventListener(moveEvent, onMove as EventListener)
      window.removeEventListener(endEvent, onEnd)
      window.removeEventListener('touchcancel', onEnd)
      stopResize = null
      // Nudge xterm's ResizeObserver in case the flex reflow landed in the
      // same frame.
      window.dispatchEvent(new Event('resize'))
      options.onSettled?.()
    }

    stopResize = onEnd
    window.addEventListener(
      moveEvent,
      onMove as EventListener,
      { passive: !isTouch } as AddEventListenerOptions
    )
    window.addEventListener(endEvent, onEnd)
    window.addEventListener('touchcancel', onEnd)
  }

  function reset() {
    options.setWidth(SIDEBAR_WIDTH_DEFAULT)
    window.dispatchEvent(new Event('resize'))
  }

  /** Drop listeners if the component unmounts mid-drag. */
  function stop() {
    stopResize?.()
  }

  return { resizing, start, reset, stop }
}
