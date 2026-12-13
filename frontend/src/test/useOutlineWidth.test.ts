import { beforeEach, describe, expect, it } from 'vitest'
import { ref } from 'vue'
import { useOutlineWidth } from '../composables/workspace/useOutlineWidth'

const KEY = 'dinotty.outline.width'

function setup(stored: string | null = null) {
  if (stored === null) localStorage.removeItem(KEY)
  else localStorage.setItem(KEY, stored)
  const mobile = ref(false)
  const panelEl = ref<HTMLElement | null>(null)
  const width = useOutlineWidth({ mobile, panelEl })
  return { mobile, panelEl, ...width }
}

describe('useOutlineWidth', () => {
  beforeEach(() => localStorage.clear())

  it('starts at the default and clamps a stored width into range', () => {
    expect(setup().width.value).toBe(300)
    expect(setup('9999').width.value).toBe(480)
    expect(setup('10').width.value).toBe(220)
    expect(setup('not-a-number').width.value).toBe(300)
  })

  it('resets to the default and persists it', () => {
    const panel = setup('400')
    panel.resetWidth()
    expect(panel.width.value).toBe(300)
    expect(localStorage.getItem(KEY)).toBe('300')
  })

  it('derives the width from the pointer while resizing, and persists on release', () => {
    const panel = setup()
    panel.panelEl.value = {
      parentElement: {
        getBoundingClientRect: () => ({ right: 800, width: 1200 }),
      },
    } as unknown as HTMLElement

    panel.onResizeStart({ preventDefault() {} } as PointerEvent)
    expect(panel.resizing.value).toBe(true)

    panel.onPointerMove({ clientX: 500 } as PointerEvent)
    expect(panel.width.value).toBe(300)

    panel.endResize()
    expect(panel.resizing.value).toBe(false)
    expect(localStorage.getItem(KEY)).toBe('300')
  })

  it('ignores pointer moves when not resizing or on mobile', () => {
    const panel = setup('350')
    panel.onPointerMove({ clientX: 0 } as PointerEvent)
    expect(panel.width.value).toBe(350)

    panel.mobile.value = true
    panel.onResizeStart({ preventDefault() {} } as PointerEvent)
    expect(panel.resizing.value).toBe(false)
  })
})
