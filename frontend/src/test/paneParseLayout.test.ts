import { describe, expect, it } from 'vitest'
import { parsePaneLayout, type PaneLayout } from '../types/pane'

function leaf(paneId: string): PaneLayout {
  return { type: 'leaf', paneId, title: paneId, ratio: 1, zoomed: false }
}

describe('parsePaneLayout', () => {
  it('passes a leaf through as the same object', () => {
    const value = leaf('a')
    expect(parsePaneLayout(value)).toBe(value)
  })

  it('passes a split tree through as the same object', () => {
    const value: PaneLayout = {
      type: 'split',
      id: 'root',
      direction: 'horizontal',
      children: [
        leaf('a'),
        {
          type: 'split',
          id: 's-1',
          direction: 'vertical',
          children: [leaf('b'), leaf('c')],
          ratios: [0.5, 0.5],
        },
      ],
      ratios: [0.5, 0.5],
    }
    expect(parsePaneLayout(value)).toBe(value)
  })

  it('accepts the older layouts the server still stores', () => {
    // No split id, and a position where the axis now goes. The server (and
    // the one-time localStorage migration) normalizes these; this boundary
    // only validates shape, so they must not be rejected here.
    const legacy = {
      type: 'split',
      direction: 'left',
      children: [leaf('a'), leaf('b')],
    }
    expect(parsePaneLayout(legacy)).toBe(legacy)
  })

  it('rejects values that are not a layout', () => {
    for (const value of [undefined, null, false, 0, 'leaf', [], [leaf('a')], {}]) {
      expect(parsePaneLayout(value)).toBeNull()
    }
  })

  it('rejects a node of an unknown kind', () => {
    expect(parsePaneLayout({ type: 'preview', paneId: 'a' })).toBeNull()
  })

  it('rejects a leaf without a string paneId', () => {
    expect(
      parsePaneLayout({ type: 'leaf', paneId: 7, title: 'x', ratio: 1, zoomed: false })
    ).toBeNull()
    expect(parsePaneLayout({ type: 'leaf', title: 'x', ratio: 1, zoomed: false })).toBeNull()
  })

  it('rejects a split without a children array', () => {
    expect(parsePaneLayout({ type: 'split', direction: 'horizontal' })).toBeNull()
    expect(parsePaneLayout({ type: 'split', direction: 'horizontal', children: 'a' })).toBeNull()
  })

  it('rejects a tree that has one malformed node, however deep', () => {
    const tree = {
      type: 'split',
      id: 'root',
      direction: 'horizontal',
      children: [
        leaf('a'),
        {
          type: 'split',
          id: 's-1',
          direction: 'vertical',
          children: [leaf('b'), { type: 'leaf', paneId: 3 }],
          ratios: [0.5, 0.5],
        },
      ],
      ratios: [0.5, 0.5],
    }
    expect(parsePaneLayout(tree)).toBeNull()
  })
})
