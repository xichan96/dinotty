import { describe, expect, it, vi, beforeEach, afterEach } from 'vitest'
import { nextTick, ref } from 'vue'
import { useSidebarResize } from '../composables/layout/useSidebarResize'
import { SIDEBAR_WIDTH_DEFAULT } from '../composables/layout/useTabPlacement'

function mountBar(left: number, right: number): HTMLElement {
  document.body.innerHTML = '<div id="tab-bar"><div id="resizer"></div></div>'
  const bar = document.getElementById('tab-bar') as HTMLElement
  bar.getBoundingClientRect = () =>
    ({ left, right, top: 0, bottom: 600, width: right - left, height: 600 }) as DOMRect
  return document.getElementById('resizer') as HTMLElement
}

function setup(mode: 'left' | 'right' = 'left', vertical = true) {
  const setWidth = vi.fn()
  const onSettled = vi.fn()
  const isVertical = ref(vertical)
  const resize = useSidebarResize({
    isVertical,
    getMode: () => mode,
    setWidth,
    onSettled,
  })
  return { resize, setWidth, onSettled, isVertical }
}

describe('useSidebarResize', () => {
  beforeEach(() => {
    document.body.innerHTML = ''
  })

  afterEach(() => {
    document.body.innerHTML = ''
  })

  it('measures from the left edge when the bar is docked left', async () => {
    const resizer = mountBar(50, 850)
    const { resize, setWidth } = setup('left')

    resize.start({ currentTarget: resizer } as unknown as MouseEvent)
    expect(resize.resizing.value).toBe(true)
    window.dispatchEvent(new MouseEvent('mousemove', { clientX: 420 }))
    expect(setWidth).toHaveBeenLastCalledWith(370)

    window.dispatchEvent(new MouseEvent('mouseup'))
    await nextTick()
    expect(resize.resizing.value).toBe(false)
  })

  it('mirrors the delta when the bar is docked right', () => {
    const resizer = mountBar(50, 850)
    const { resize, setWidth } = setup('right')

    resize.start({ currentTarget: resizer } as unknown as MouseEvent)
    window.dispatchEvent(new MouseEvent('mousemove', { clientX: 600 }))
    expect(setWidth).toHaveBeenLastCalledWith(250)

    window.dispatchEvent(new MouseEvent('mouseup'))
  })

  it('does nothing when the bar is not docked vertically', () => {
    const resizer = mountBar(0, 800)
    const { resize, setWidth } = setup('left', false)

    resize.start({ currentTarget: resizer } as unknown as MouseEvent)
    window.dispatchEvent(new MouseEvent('mousemove', { clientX: 400 }))
    expect(resize.resizing.value).toBe(false)
    expect(setWidth).not.toHaveBeenCalled()
  })

  it('ignores a second mouse-down while a drag is in flight', () => {
    const resizer = mountBar(0, 800)
    const { resize, setWidth } = setup('left')

    resize.start({ currentTarget: resizer } as unknown as MouseEvent)
    resize.start({ currentTarget: resizer } as unknown as MouseEvent)
    window.dispatchEvent(new MouseEvent('mousemove', { clientX: 350 }))
    expect(setWidth).toHaveBeenCalledTimes(1)

    window.dispatchEvent(new MouseEvent('mouseup'))
  })

  it('stops following the pointer after mouse-up and reports the settle', async () => {
    const resizer = mountBar(0, 800)
    const { resize, setWidth, onSettled } = setup('left')

    resize.start({ currentTarget: resizer } as unknown as MouseEvent)
    window.dispatchEvent(new MouseEvent('mouseup'))
    await nextTick()
    window.dispatchEvent(new MouseEvent('mousemove', { clientX: 500 }))

    expect(setWidth).not.toHaveBeenCalled()
    expect(onSettled).toHaveBeenCalledTimes(1)
  })

  it('resets to the default width', () => {
    const { resize, setWidth } = setup()

    resize.reset()
    expect(setWidth).toHaveBeenCalledWith(SIDEBAR_WIDTH_DEFAULT)
  })

  it('stop() ends an in-flight drag without settling twice', async () => {
    const resizer = mountBar(0, 800)
    const { resize, setWidth } = setup('left')

    resize.start({ currentTarget: resizer } as unknown as MouseEvent)
    resize.stop()
    await nextTick()
    window.dispatchEvent(new MouseEvent('mousemove', { clientX: 400 }))
    expect(setWidth).not.toHaveBeenCalled()
  })
})
