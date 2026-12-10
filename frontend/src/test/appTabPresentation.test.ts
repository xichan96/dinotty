import { describe, expect, it, vi } from 'vitest'
import {
  buildNotificationPaneLabels,
  buildTabIndicators,
  visibleTabs,
  workspaceIdOfTab,
  type MatchWorkspace,
} from '../utils/appTabPresentation'
import { DEFAULT_WORKSPACE_ID } from '../composables/workspace/useWorkspaces'
import type { Tab, TerminalTab } from '../types/pane'

const leaf = (paneId: string, title = paneId) => ({
  type: 'leaf' as const,
  paneId,
  title,
  ratio: 1,
  zoomed: false,
})

function terminal(partial: Partial<TerminalTab> & { paneId: string }): TerminalTab {
  return {
    type: 'terminal',
    layout: {
      type: 'split',
      id: 's',
      direction: 'horizontal',
      ratios: [1],
      children: [leaf(partial.paneId)],
    },
    activePaneId: partial.paneId,
    paneMru: [partial.paneId],
    broadcastMode: false,
    broadcastActivity: 0,
    ...partial,
  }
}

const wsA = { id: 'ws-a', name: 'Alpha' }
const wsDefault = { id: DEFAULT_WORKSPACE_ID, name: 'Default' }

const match: MatchWorkspace = (cwd, connectionId, workspaceId) => {
  if (workspaceId === 'ws-a') return wsA
  if (workspaceId === DEFAULT_WORKSPACE_ID) return wsDefault
  if (cwd.startsWith('/alpha')) return wsA
  return null
}

describe('appTabPresentation', () => {
  it('resolves a tab workspace from plugin ids, explicit ids and cwd', () => {
    expect(
      workspaceIdOfTab(
        { type: 'plugin', paneId: 'p', title: 'P', pluginId: 'p', workspaceId: 'ws-a' },
        match
      )
    ).toBe('ws-a')
    expect(workspaceIdOfTab(terminal({ paneId: 't', cwd: '/alpha/x' }), match)).toBe('ws-a')
    expect(workspaceIdOfTab(terminal({ paneId: 't', cwd: '/elsewhere' }), match)).toBeNull()
  })

  it('hides detached and missing tabs, keeps plugins, and renumbers indices', () => {
    const tabs: Tab[] = [
      terminal({ paneId: 'a', cwd: '/alpha/1' }),
      terminal({ paneId: 'b', cwd: '/elsewhere' }),
      { type: 'plugin', paneId: 'pl', title: 'Plugin', pluginId: 'pl' },
    ]
    const list = [{ paneId: 'a' }, { paneId: 'b' }, { paneId: 'pl' }, { paneId: 'gone' }]

    const all = visibleTabs(list, tabs, {
      isDetached: (id) => id === 'b',
      matchWorkspace: match,
      activeWorkspaceId: null,
    })
    expect(all.map((t) => t.paneId)).toEqual(['pl'])
    expect(all[0].index).toBe(1)

    const alpha = visibleTabs(list, tabs, {
      isDetached: () => false,
      matchWorkspace: match,
      activeWorkspaceId: 'ws-a',
    })
    expect(alpha.map((t) => t.paneId)).toEqual(['a', 'pl'])
    expect(alpha.map((t) => t.index)).toEqual([1, 2])
  })

  it('rolls up severity across all leaves of a split tab, only when enabled', () => {
    const tab = terminal({ paneId: 't' })
    tab.layout = {
      type: 'split',
      id: 's',
      direction: 'horizontal',
      ratios: [0.5, 0.5],
      children: [leaf('a'), leaf('b')],
    }
    const aggregate = vi.fn((ids: string[]) => (ids.includes('b') ? 'error' : null))

    expect(buildTabIndicators([tab], false, aggregate)).toEqual({})
    expect(aggregate).not.toHaveBeenCalled()
    expect(buildTabIndicators([tab], true, aggregate)).toEqual({ t: 'error' })
    expect(aggregate).toHaveBeenCalledWith(['t', 'a', 'b'])
  })

  it('labels notification panes with workspace and split context', () => {
    const single = terminal({ paneId: 'a', cwd: '/alpha/x' })
    const split = terminal({ paneId: 't', cwd: '/alpha/y', customTitle: 'Main' })
    split.layout = {
      type: 'split',
      id: 's',
      direction: 'horizontal',
      ratios: [0.5, 0.5],
      children: [leaf('t', 'Main'), leaf('b', 'Shell')],
    }
    const plugin: Tab = {
      type: 'plugin',
      paneId: 'pl',
      title: 'Browser',
      pluginId: 'pl',
      workspaceId: 'ws-a',
    }

    expect(buildNotificationPaneLabels([single, split, plugin], [wsA, wsDefault], match)).toEqual({
      a: 'Alpha › a',
      t: 'Alpha › Main',
      b: 'Alpha › Main / Shell',
      pl: 'Alpha › Browser',
    })
  })
})
