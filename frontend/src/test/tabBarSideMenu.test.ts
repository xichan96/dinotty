import { describe, expect, it } from 'vitest'
import { sideMenuOverflows } from '../utils/tabBarSideMenu'

function wrap(rect: Partial<DOMRect>, barRect?: Partial<DOMRect>): HTMLElement {
  const el = document.createElement('div')
  const bar = document.createElement('div')
  bar.id = 'tab-bar'
  bar.getBoundingClientRect = () => ({ left: 0, right: 0, ...barRect }) as DOMRect
  el.getBoundingClientRect = () => ({ left: 0, right: 0, ...rect }) as DOMRect
  el.closest = () => (barRect ? bar : null)
  return el
}

describe('sideMenuOverflows', () => {
  it('checks the right edge when docked left', () => {
    expect(sideMenuOverflows(wrap({ right: 500 }), 200, false, 800)).toBe(false)
    expect(sideMenuOverflows(wrap({ right: 700 }), 200, false, 850)).toBe(true)
  })

  it('checks the left edge when docked right', () => {
    expect(sideMenuOverflows(wrap({ left: 300 }), 200, true, 800)).toBe(false)
    expect(sideMenuOverflows(wrap({ left: 100 }), 200, true, 800)).toBe(true)
  })

  it('uses the enclosing #tab-bar rect when present', () => {
    expect(sideMenuOverflows(wrap({ right: 100 }, { right: 790 }), 20, false, 800)).toBe(true)
  })
})
