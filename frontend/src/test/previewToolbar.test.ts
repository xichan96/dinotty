import { describe, expect, it } from 'vitest'
import {
  normalizePreviewToolbarItems,
  previewToolbarLabel,
  splitPreviewToolbarItems,
} from '../utils/previewToolbar'

describe('preview toolbar settings', () => {
  it('uses all toolbar actions in the default order when settings are absent', () => {
    expect(normalizePreviewToolbarItems(undefined)).toEqual([
      { id: 'broadcast', visible: true },
      { id: 'new_tab', visible: true },
      { id: 'plugins', visible: true },
      { id: 'files', visible: true },
      { id: 'web', visible: true },
      { id: 'reload', visible: true },
      { id: 'settings', visible: true },
      { id: 'notifications', visible: true },
    ])
  })

  it('preserves a valid custom order and puts missing actions back into the toolbar', () => {
    expect(normalizePreviewToolbarItems([{ id: 'web', visible: false }])).toEqual([
      { id: 'web', visible: false },
      { id: 'broadcast', visible: true },
      { id: 'new_tab', visible: true },
      { id: 'plugins', visible: true },
      { id: 'files', visible: true },
      { id: 'reload', visible: true },
      { id: 'settings', visible: true },
      { id: 'notifications', visible: true },
    ])
  })

  it('discards unknown and duplicate actions', () => {
    expect(
      normalizePreviewToolbarItems([
        { id: 'files', visible: false },
        { id: 'files', visible: true },
        { id: 'unknown', visible: false },
      ])
    ).toEqual([
      { id: 'files', visible: false },
      { id: 'broadcast', visible: true },
      { id: 'new_tab', visible: true },
      { id: 'plugins', visible: true },
      { id: 'web', visible: true },
      { id: 'reload', visible: true },
      { id: 'settings', visible: true },
      { id: 'notifications', visible: true },
    ])
  })

  it('always shows fixed actions even if a hand-edited setting tries to hide them', () => {
    expect(normalizePreviewToolbarItems([{ id: 'settings', visible: false }])).toEqual([
      { id: 'settings', visible: true },
      { id: 'broadcast', visible: true },
      { id: 'new_tab', visible: true },
      { id: 'plugins', visible: true },
      { id: 'files', visible: true },
      { id: 'web', visible: true },
      { id: 'reload', visible: true },
      { id: 'notifications', visible: true },
    ])
  })
})

describe('toolbar splitting and labels', () => {
  it('separates visible slots from hidden toggleable ones', () => {
    const items = normalizePreviewToolbarItems([
      { id: 'files', visible: false },
      { id: 'web', visible: true },
      { id: 'reload', visible: true },
    ])
    const { visible, hidden } = splitPreviewToolbarItems(items)
    expect(visible.map((i) => i.id)).toEqual([
      'web',
      'reload',
      'broadcast',
      'new_tab',
      'plugins',
      'settings',
      'notifications',
    ])
    expect(hidden.map((i) => i.id)).toEqual(['files'])
  })

  it('labels every slot through the translator', () => {
    const t = (key: string) => `t:${key}`
    expect(previewToolbarLabel('broadcast', t)).toBe('t:settings.previewToolbar.broadcast')
    expect(previewToolbarLabel('files', t)).toBe('t:previewPanel.switchFiles')
    expect(previewToolbarLabel('notifications', t)).toBe('t:notification.title')
  })
})
