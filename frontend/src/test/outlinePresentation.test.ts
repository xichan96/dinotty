import { describe, expect, it } from 'vitest'
import { iconClass, iconText, labelSegments, metaFor } from '../utils/outlinePresentation'
import type { OutlineItem } from '../types/outline'

function item(partial: Partial<OutlineItem>): OutlineItem {
  return {
    id: 'x',
    label: 'label',
    line: 1,
    depth: 0,
    kind: 'function',
    ...partial,
  } as OutlineItem
}

describe('outlinePresentation', () => {
  it('maps each kind to its badge glyph', () => {
    expect(iconText(item({ kind: 'heading', level: 3 }))).toBe('H3')
    expect(iconText(item({ kind: 'function' }))).toBe('ƒ')
    expect(iconText(item({ kind: 'method' }))).toBe('ƒ')
    expect(iconText(item({ kind: 'object' }))).toBe('{}')
    expect(iconText(item({ kind: 'array' }))).toBe('[]')
    expect(iconText(item({ kind: 'unknown' as any }))).toBe('·')
  })

  it('maps kinds to their CSS badge class', () => {
    expect(iconClass(item({ kind: 'heading' }))).toBe('hbadge')
    expect(iconClass(item({ kind: 'method' }))).toBe('kind-fn')
    expect(iconClass(item({ kind: 'scalar' }))).toBe('kind-leaf')
    expect(iconClass(item({ kind: 'class' }))).toBe('kind-class')
  })

  it('splits labels around every case-insensitive filter match', () => {
    expect(labelSegments('renderPane', 'pane')).toEqual([
      { text: 'render', match: false },
      { text: 'Pane', match: true },
    ])
    expect(labelSegments('panePane', 'pane')).toEqual([
      { text: 'pane', match: true },
      { text: 'Pane', match: true },
    ])
    expect(labelSegments('renderPane', '')).toEqual([{ text: 'renderPane', match: false }])
    expect(labelSegments('renderPane', 'zzz')).toEqual([{ text: 'renderPane', match: false }])
  })

  it('shows the signature for structured outlines and the line otherwise', () => {
    expect(metaFor(item({ line: 42, value: 'function render()' }), true)).toBe('function render()')
    expect(metaFor(item({ line: 42 }), true)).toBe('')
    expect(metaFor(item({ line: 42 }), false)).toBe('42')
  })
})
