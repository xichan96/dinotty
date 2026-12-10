import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  TABS_STORAGE_VERSION,
  loadPersistedTabs,
  savePersistedTabs,
} from '../composables/layout/tabsStorage'
import { scopedKey } from '../composables/remote/serverScope'

const SCOPED = scopedKey('dinotty_tabs')
const LEGACY_GLOBAL = 'dinotty_tabs'

const leaf = (paneId: string) => ({
  type: 'leaf',
  paneId,
  title: paneId,
  ratio: 1,
  zoomed: false,
})

function legacyPayload() {
  return {
    tabs: [
      {
        type: 'terminal',
        paneId: 'tab-1',
        activePaneId: 'a',
        layout: {
          type: 'split',
          // Legacy position value, no id.
          direction: 'top',
          children: [
            leaf('a'),
            {
              type: 'split',
              direction: 'right',
              children: [leaf('b'), leaf('c')],
            },
          ],
        },
      },
    ],
    activeIdx: 0,
  }
}

function saved(): any {
  return JSON.parse(localStorage.getItem(SCOPED)!)
}

describe('tabsStorage migration', () => {
  beforeEach(() => {
    localStorage.clear()
    vi.restoreAllMocks()
  })

  it('normalizes legacy directions and missing split ids once, then persists v2', () => {
    localStorage.setItem(SCOPED, JSON.stringify(legacyPayload()))

    const tabs = loadPersistedTabs() as any[]
    const root = tabs[0].layout
    expect(root.direction).toBe('vertical') // top -> vertical
    expect(root.children[1].direction).toBe('horizontal') // right -> horizontal
    expect(typeof root.id).toBe('string')
    expect(root.id.length).toBeGreaterThan(0)
    expect(typeof root.children[1].id).toBe('string')

    const payload = saved()
    expect(payload.version).toBe(TABS_STORAGE_VERSION)
    expect(payload.activeIdx).toBe(0)
    expect(payload.tabs[0].layout.direction).toBe('vertical')

    // A second load uses the stored ids; the migration does not rerun.
    const firstId = root.id
    const again = loadPersistedTabs() as any[]
    expect(again[0].layout.id).toBe(firstId)
  })

  it('leaves leaves and layout-less plugin tabs untouched', () => {
    localStorage.setItem(
      SCOPED,
      JSON.stringify({
        tabs: [
          { type: 'terminal', paneId: 't', layout: leaf('t') },
          { type: 'plugin', paneId: 'p', title: 'P', pluginId: 'p' },
        ],
      })
    )

    const tabs = loadPersistedTabs() as any[]
    expect(tabs[0].layout).toEqual(leaf('t'))
    expect(tabs[1]).toEqual({ type: 'plugin', paneId: 'p', title: 'P', pluginId: 'p' })
  })

  it('migrates the pre-namespacing global key on the local server and removes it', () => {
    localStorage.setItem(LEGACY_GLOBAL, JSON.stringify(legacyPayload()))

    const tabs = loadPersistedTabs() as any[]
    expect(tabs).toHaveLength(1)
    expect(saved().version).toBe(TABS_STORAGE_VERSION)
    expect(localStorage.getItem(LEGACY_GLOBAL)).toBeNull()
  })

  it('does not rewrite a payload that already has the current version', () => {
    const current = {
      version: TABS_STORAGE_VERSION,
      tabs: [{ type: 'terminal', paneId: 't', layout: leaf('t') }],
      activeIdx: -1,
    }
    localStorage.setItem(SCOPED, JSON.stringify(current))
    const setItem = vi.spyOn(Storage.prototype, 'setItem')

    const tabs = loadPersistedTabs() as any[]
    expect(tabs).toHaveLength(1)
    expect(setItem).not.toHaveBeenCalled()
  })

  it('returns no tabs when the stored payload is corrupt', () => {
    localStorage.setItem(SCOPED, '{not json')
    expect(loadPersistedTabs()).toEqual([])
  })

  it('writes the current version when saving', () => {
    savePersistedTabs([{ type: 'terminal', paneId: 't', layout: leaf('t') }], 0)
    const payload = saved()
    expect(payload.version).toBe(TABS_STORAGE_VERSION)
    expect(payload.activeIdx).toBe(0)
    expect(payload.tabs).toHaveLength(1)
  })
})
