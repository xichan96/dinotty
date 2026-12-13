import { describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import { useAppTabDrag } from '../composables/layout/useAppTabDrag'
import type { Tab, TerminalTab } from '../types/pane'

/**
 * Characterization of the shell's tab / split drag wiring. These handlers
 * only translate drop events into split-pane calls; the tests pin the exact
 * arguments (direction mapping, self-loop guard, detach fallback) so moving
 * the code out of `useAppCore` cannot change behavior.
 */

const leaf = (paneId: string) => ({
  type: 'leaf' as const,
  paneId,
  title: paneId,
  ratio: 1,
  zoomed: false,
})

function terminal(partial: Partial<TerminalTab> & { paneId: string }): TerminalTab {
  return {
    type: 'terminal',
    layout: leaf(partial.paneId),
    activePaneId: partial.paneId,
    paneMru: [partial.paneId],
    broadcastMode: false,
    broadcastActivity: 0,
    ...partial,
  }
}

function setup(tab: TerminalTab) {
  const tabs = ref<Tab[]>([tab])
  const activePaneId = ref<string | null>(tab.paneId)
  const persist = vi.fn()
  const sendLayoutSync = vi.fn()
  const splitPane = {
    movePaneToTab: vi.fn(async () => true),
    promotePaneToTab: vi.fn(async () => 'new-tab'),
    moveTabToPane: vi.fn(async () => true),
    focusPane: vi.fn(),
  }
  const detachedWindows = { detachTab: vi.fn(async () => true) }
  const commitLocalActivePane = vi.fn()
  const drag = useAppTabDrag({
    tabs,
    activePaneId,
    persist,
    sendLayoutSync,
    splitPane: splitPane as any,
    detachedWindows: detachedWindows as any,
    commitLocalActivePane,
  })
  return {
    drag,
    tabs,
    activePaneId,
    persist,
    sendLayoutSync,
    splitPane,
    detachedWindows,
    commitLocalActivePane,
  }
}

describe('useAppTabDrag', () => {
  it('persists and syncs the layout when a terminal divider drag ends', () => {
    const tab = terminal({ paneId: 't1' })
    const { drag, persist, sendLayoutSync } = setup(tab)
    drag.onDividerDragEnd(tab)
    expect(persist).toHaveBeenCalledTimes(1)
    expect(sendLayoutSync).toHaveBeenCalledWith('t1', tab.layout, 't1')
  })

  it('ignores divider drag end for non-terminal tabs', () => {
    const tab = terminal({ paneId: 't1' })
    const { drag, persist, sendLayoutSync } = setup(tab)
    drag.onDividerDragEnd({ type: 'plugin', paneId: 'p', title: 'P', pluginId: 'x' })
    expect(persist).not.toHaveBeenCalled()
    expect(sendLayoutSync).not.toHaveBeenCalled()
  })

  it('maps left/right drops to the left zone and every other zone to the right', () => {
    const tab = terminal({ paneId: 'dst' })
    const { drag, splitPane } = setup(tab)
    drag.onDropOnTab('src-tab', 'src-pane', 'dst', 'left')
    drag.onDropOnTab('src-tab', 'src-pane', 'dst', 'top')
    expect(splitPane.movePaneToTab.mock.calls).toEqual([
      ['src-tab', 'src-pane', 'dst', 'dst', 'left'],
      ['src-tab', 'src-pane', 'dst', 'dst', 'right'],
    ])
    drag.onDropOnTab('src-tab', 'src-pane', 'dst', 'right')
    drag.onDropOnTab('src-tab', 'src-pane', 'dst', 'bottom')
    expect(splitPane.movePaneToTab.mock.calls.slice(2)).toEqual([
      ['src-tab', 'src-pane', 'dst', 'dst', 'left'],
      ['src-tab', 'src-pane', 'dst', 'dst', 'right'],
    ])
  })

  it('drops on the destination tab active pane and ignores unknown tabs', () => {
    const tab = terminal({ paneId: 'dst', activePaneId: 'dst-leaf' })
    const { drag, splitPane } = setup(tab)
    drag.onDropOnTab('src', 'pane', 'missing', 'left')
    drag.onDropOnTab('src', 'pane', 'dst', 'center')
    expect(splitPane.movePaneToTab).toHaveBeenCalledTimes(1)
    expect(splitPane.movePaneToTab).toHaveBeenCalledWith('src', 'pane', 'dst', 'dst-leaf', 'right')
  })

  it('promotes an extracted pane to its own tab', () => {
    const tab = terminal({ paneId: 't1' })
    const { drag, splitPane } = setup(tab)
    drag.onDropExtract('t1', 'leaf-1', 0)
    expect(splitPane.promotePaneToTab).toHaveBeenCalledWith('t1', 'leaf-1')
  })

  it('detaches a single-pane tab without promoting it', async () => {
    const tab = terminal({ paneId: 't1' })
    const { drag, splitPane, detachedWindows } = setup(tab)
    await drag.detachPaneToWindow('t1', 't1')
    expect(splitPane.promotePaneToTab).not.toHaveBeenCalled()
    expect(detachedWindows.detachTab).toHaveBeenCalledWith('t1')
  })

  it('promotes a split pane before opening it in a native window', async () => {
    const tab = terminal({
      paneId: 't1',
      layout: {
        type: 'split',
        id: 's',
        direction: 'horizontal',
        ratios: [1, 1],
        children: [leaf('a'), leaf('b')],
      },
    })
    const { drag, splitPane, detachedWindows } = setup(tab)
    await drag.detachPaneToWindow('t1', 'b')
    expect(splitPane.promotePaneToTab).toHaveBeenCalledWith('t1', 'b', { activate: false })
    expect(detachedWindows.detachTab).toHaveBeenCalledWith('new-tab')
  })

  it('keeps the extracted pane active when the native window fails to open', async () => {
    const tab = terminal({
      paneId: 't1',
      layout: {
        type: 'split',
        id: 's',
        direction: 'horizontal',
        ratios: [1, 1],
        children: [leaf('a'), leaf('b')],
      },
    })
    const { drag, detachedWindows, commitLocalActivePane } = setup(tab)
    detachedWindows.detachTab.mockResolvedValue(false)
    await drag.detachPaneToWindow('t1', 'b')
    expect(commitLocalActivePane).toHaveBeenCalledWith('new-tab')
  })

  it('merges a source tab into a pane of another tab and guards self-loops', () => {
    const tab = terminal({
      paneId: 'dst',
      layout: {
        type: 'split',
        id: 's',
        direction: 'horizontal',
        ratios: [1, 1],
        children: [leaf('dst'), leaf('target')],
      },
    })
    const { drag, splitPane } = setup(tab)
    drag.onMergeTabIntoPane('src', 'target', 'left')
    expect(splitPane.moveTabToPane).toHaveBeenCalledWith('src', 'dst', 'target', 'left')

    splitPane.moveTabToPane.mockClear()
    drag.onMergeTabIntoPane('dst', 'target', 'left')
    expect(splitPane.moveTabToPane).not.toHaveBeenCalled()
  })

  it('switches the active tab while hovering over a tab during a pane drag', () => {
    const tab = terminal({ paneId: 't1' })
    const second = terminal({ paneId: 't2' })
    const { drag, tabs, activePaneId } = setup(tab)
    tabs.value = [tab, second]
    drag.onPaneDragHoverSwitch(new CustomEvent('hover', { detail: { tabId: 't2' } }))
    expect(activePaneId.value).toBe('t2')
  })

  it('ignores hover events without a tab id', () => {
    const tab = terminal({ paneId: 't1' })
    const { drag, activePaneId } = setup(tab)
    drag.onPaneDragHoverSwitch(new CustomEvent('hover'))
    drag.onPaneDragHoverSwitch(new CustomEvent('hover', { detail: { tabId: 'gone' } }))
    expect(activePaneId.value).toBe('t1')
  })
})
