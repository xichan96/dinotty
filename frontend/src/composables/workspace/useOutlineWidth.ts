import { ref, type Ref } from 'vue'

const MIN_WIDTH = 220
const MAX_WIDTH = 480
const DEFAULT_WIDTH = 300
const WIDTH_KEY = 'dinotty.outline.width'

export interface OutlineWidthOptions {
  /** The panel is a mobile sheet: width is not user-resizable there. */
  mobile: Ref<boolean>
  /** The panel element; its parent bounds the drag. */
  panelEl: Ref<HTMLElement | null>
}

export interface OutlineWidth {
  width: Ref<number>
  resizing: Ref<boolean>
  onResizeStart: (event: PointerEvent) => void
  /** Exposed for the drag handlers and for tests; `attach` wires them. */
  onPointerMove: (event: PointerEvent) => void
  endResize: () => void
  resetWidth: () => void
  /** Register the window listeners; the component calls this in `onMounted`. */
  attach: () => void
  /** Remove the listeners and the drag class; call in `onBeforeUnmount`. */
  detach: () => void
}

function clampWidth(value: number, max = MAX_WIDTH): number {
  return Math.min(Math.max(MIN_WIDTH, Math.round(value)), Math.max(MIN_WIDTH, max))
}

function loadWidth(): number {
  try {
    const stored = Number(localStorage.getItem(WIDTH_KEY))
    if (Number.isFinite(stored) && stored > 0) return clampWidth(stored)
  } catch {
    // Storage can be unavailable in private or test contexts.
  }
  return DEFAULT_WIDTH
}

/**
 * The outline panel's draggable width: derived from the pointer while the
 * handle is held, persisted to localStorage on release, reset by double-click.
 *
 * Kept out of `OutlinePanel.vue` so the clamping and persistence can be tested
 * without mounting the panel.
 */
export function useOutlineWidth(opts: OutlineWidthOptions): OutlineWidth {
  const width = ref(loadWidth())
  const resizing = ref(false)

  function persistWidth(): void {
    try {
      localStorage.setItem(WIDTH_KEY, String(width.value))
    } catch {
      // Ignore storage failures; the in-memory width still applies.
    }
  }

  function onResizeStart(event: PointerEvent): void {
    if (opts.mobile.value) return
    event.preventDefault()
    resizing.value = true
    document.body.classList.add('outline-resizing')
  }

  function onPointerMove(event: PointerEvent): void {
    if (!resizing.value) return
    const parent = opts.panelEl.value?.parentElement
    const rect = parent?.getBoundingClientRect()
    const right = rect?.right ?? window.innerWidth
    const max = Math.min(MAX_WIDTH, (rect?.width ?? window.innerWidth) - 64)
    width.value = clampWidth(right - event.clientX, max)
  }

  function endResize(): void {
    if (!resizing.value) return
    resizing.value = false
    document.body.classList.remove('outline-resizing')
    persistWidth()
  }

  function resetWidth(): void {
    width.value = DEFAULT_WIDTH
    persistWidth()
  }

  function attach(): void {
    window.addEventListener('pointermove', onPointerMove)
    window.addEventListener('pointerup', endResize)
    window.addEventListener('pointercancel', endResize)
  }

  function detach(): void {
    window.removeEventListener('pointermove', onPointerMove)
    window.removeEventListener('pointerup', endResize)
    window.removeEventListener('pointercancel', endResize)
    document.body.classList.remove('outline-resizing')
  }

  return { width, resizing, onResizeStart, onPointerMove, endResize, resetWidth, attach, detach }
}
