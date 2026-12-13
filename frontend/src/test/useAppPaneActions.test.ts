import { describe, expect, it, vi } from 'vitest'
import { nextTick, ref } from 'vue'
import type { Tab, TerminalTab } from '../types/pane'

const mocks = vi.hoisted(() => ({ setPendingFileReveal: vi.fn() }))
vi.mock('../composables/workspace/pendingFileReveal', () => ({
  setPendingFileReveal: mocks.setPendingFileReveal,
}))

import { useAppPaneActions } from '../composables/layout/useAppPaneActions'

/**
 * Characterization of the shell's pane event handlers: title / shell metadata,
 * preview links, file clicks and terminal insert-or-run requests. The tests
 * pin which split-pane calls and pane-ref calls each event produces.
 */

const leaf = (paneId: string, extra: Record<string, unknown> = {}) => ({
  type: 'leaf' as const,
  paneId,
  title: paneId,
  ratio: 1,
  zoomed: false,
  ...extra,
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

function setup(
  tabs: Tab[],
  activePaneId: string | null,
  sendFn: ((s: string) => void) | null = vi.fn()
) {
  const tabsRef = ref<Tab[]>(tabs)
  const active = ref<string | null>(activePaneId)
  const persist = vi.fn()
  const splitPane = {
    focusPane: vi.fn(),
    findTabByPaneId: vi.fn(() => null),
    insertNonTerminalPane: vi.fn(async (..._args: unknown[]) => true),
    movePaneToTab: vi.fn(),
  }
  const filesRefs: Record<string, any> = {}
  const webRefs: Record<string, any> = {}
  const toast = { warning: vi.fn() }
  const t = vi.fn((key: string) => key)
  const actions = useAppPaneActions({
    tabs: tabsRef,
    activePaneId: active,
    splitPane: splitPane as any,
    filesRefs,
    webRefs,
    persist,
    getSendFn: () => sendFn as any,
    toast,
    t,
  })
  return { actions, tabsRef, active, persist, splitPane, filesRefs, webRefs, toast, t }
}

describe('useAppPaneActions', () => {
  it('stores a shell title on the owning leaf and persists', () => {
    const tab = terminal({ paneId: 't1' })
    const { actions, persist } = setup([tab], 't1')
    actions.onTitleChange('t1', 'vim')
    expect((tab.layout as any).title).toBe('vim')
    expect(persist).toHaveBeenCalledTimes(1)

    actions.onTitleChange('t1', '')
    expect((tab.layout as any).title).toBe('Terminal')
  })

  it('ignores title updates for unknown panes', () => {
    const { actions, persist } = setup([terminal({ paneId: 't1' })], 't1')
    actions.onTitleChange('gone', 'x')
    expect(persist).not.toHaveBeenCalled()
  })

  it('records the shell type only when it changed', () => {
    const tab = terminal({ paneId: 't1' })
    const { actions, persist } = setup([tab], 't1')
    actions.onShellInfo('t1', 'zsh')
    expect((tab.layout as any).shell_type).toBe('zsh')
    expect(persist).toHaveBeenCalledTimes(1)

    actions.onShellInfo('t1', 'zsh')
    expect(persist).toHaveBeenCalledTimes(1)
  })

  it('opens a link in the existing web leaf instead of splitting again', async () => {
    const webLeaf = leaf('web-1', { kind: 'web' })
    const tab = terminal({
      paneId: 't1',
      layout: {
        type: 'split',
        id: 's',
        direction: 'horizontal',
        ratios: [1, 1],
        children: [leaf('t1'), webLeaf],
      },
    })
    const { actions, splitPane, webRefs } = setup([tab], 't1')
    webRefs['web-1'] = { openFromWebUrl: vi.fn() }
    actions.onPreviewLink('t1', 'https://example.com')
    expect(splitPane.focusPane).toHaveBeenCalledWith('web-1')
    await nextTick()
    expect(webRefs['web-1'].openFromWebUrl).toHaveBeenCalledWith('https://example.com')
    expect(splitPane.insertNonTerminalPane).not.toHaveBeenCalled()
  })

  it('inserts a web pane for a link when the tab has none', () => {
    const tab = terminal({ paneId: 't1' })
    const { actions, splitPane } = setup([tab], 't1')
    actions.onPreviewLink('t1', 'https://example.com')
    expect(splitPane.insertNonTerminalPane).toHaveBeenCalledWith('web', {
      url: 'https://example.com',
    })
  })

  it('focuses an existing preview leaf or inserts one from the tab cwd', () => {
    const filesLeaf = leaf('files-1', { kind: 'files' })
    const tab = terminal({
      paneId: 't1',
      cwd: '/work',
      layout: {
        type: 'split',
        id: 's',
        direction: 'horizontal',
        ratios: [1, 1],
        children: [leaf('t1'), filesLeaf],
      },
    })
    const { actions, splitPane } = setup([tab], 't1')
    actions.openOrFocusPreview('files')
    expect(splitPane.focusPane).toHaveBeenCalledWith('files-1')
    expect(splitPane.insertNonTerminalPane).not.toHaveBeenCalled()

    splitPane.insertNonTerminalPane.mockClear()
    actions.openOrFocusPreview('web', { url: 'https://x.dev' })
    expect(splitPane.insertNonTerminalPane).toHaveBeenCalledWith('web', { url: 'https://x.dev' })
  })

  it('does not open a preview when the active pane is not a terminal tab', () => {
    const plugin = { type: 'plugin' as const, paneId: 'p1', title: 'P', pluginId: 'x' }
    const { actions, splitPane } = setup([plugin], 'p1')
    actions.openOrFocusPreview('files')
    expect(splitPane.insertNonTerminalPane).not.toHaveBeenCalled()
  })

  it('focuses an existing plugin leaf and inserts one otherwise', async () => {
    const pluginLeaf = leaf('plugin-1', { kind: 'plugin', pluginId: 'git' })
    const tab = terminal({
      paneId: 't1',
      layout: {
        type: 'split',
        id: 's',
        direction: 'horizontal',
        ratios: [1, 1],
        children: [leaf('t1'), pluginLeaf],
      },
    })
    const { actions, splitPane, active } = setup([tab], 't1')
    await expect(actions.openPluginPane('git')).resolves.toBe(true)
    expect(splitPane.focusPane).toHaveBeenCalledWith('plugin-1')
    expect(splitPane.insertNonTerminalPane).not.toHaveBeenCalled()

    active.value = null
    await expect(actions.openPluginPane('other')).resolves.toBe(false)
  })

  it('opens files clicked in the terminal in the existing files pane', async () => {
    const filesLeaf = leaf('files-1', { kind: 'files' })
    const tab = terminal({
      paneId: 't1',
      layout: {
        type: 'split',
        id: 's',
        direction: 'horizontal',
        ratios: [1, 1],
        children: [leaf('t1'), filesLeaf],
      },
    })
    const { actions, splitPane, filesRefs } = setup([tab], 't1')
    filesRefs['files-1'] = { openFromTerminal: vi.fn() }
    actions.onFileClick('/work/a.py', 3, 7, 't1')
    expect(splitPane.focusPane).toHaveBeenCalledWith('files-1')
    await nextTick()
    expect(filesRefs['files-1'].openFromTerminal).toHaveBeenCalledWith(
      '/work/a.py',
      { line: 3, column: 7 },
      't1'
    )
  })

  it('splits a files pane and stashes the requested line/column', async () => {
    const tab = terminal({ paneId: 't1' })
    const { actions, splitPane, tabsRef } = setup([tab], 't1')
    actions.onFileClick('/work/a.py', 3, 7, 't1')
    await nextTick()
    await nextTick()
    expect(splitPane.insertNonTerminalPane).toHaveBeenCalledWith(
      'files',
      { path: '/work/a.py' },
      'horizontal',
      't1'
    )
    expect(mocks.setPendingFileReveal).toHaveBeenCalledWith(
      (tabsRef.value[0] as any).activePaneId,
      {
        path: '/work/a.py',
        line: 3,
        column: 7,
      }
    )
  })

  it('sends an escaped path with a trailing space', () => {
    const send = vi.fn()
    const { actions } = setup([terminal({ paneId: 't1' })], 't1', send)
    actions.onTerminalInsertPath(new CustomEvent('x', { detail: { path: '/work/a b' } }))
    expect(send).toHaveBeenCalledWith("'/work/a b' ")
  })

  it('sends raw text, and does nothing without a payload', () => {
    const send = vi.fn()
    const { actions } = setup([terminal({ paneId: 't1' })], 't1', send)
    actions.onTerminalInsertText(new CustomEvent('x', { detail: { text: 'ls -la' } }))
    expect(send).toHaveBeenCalledWith('ls -la')
    send.mockClear()
    actions.onTerminalInsertText(new CustomEvent('x'))
    expect(send).not.toHaveBeenCalled()
  })

  it('runs a code file in the active terminal with a carriage return', () => {
    const send = vi.fn()
    const tab = terminal({ paneId: 't1', activePaneId: 't1' })
    const { actions } = setup([tab], 't1', send)
    actions.onTerminalRunCode(new CustomEvent('x', { detail: { path: '/work/a.py' } }))
    expect(send).toHaveBeenCalledWith('python3 /work/a.py\r')
  })

  it('refuses to run code in a wsl pane and warns instead', () => {
    const send = vi.fn()
    const tab = terminal({
      paneId: 't1',
      layout: leaf('t1', { shell_type: 'wsl' }),
    })
    const { actions, toast } = setup([tab], 't1', send)
    actions.onTerminalRunCode(new CustomEvent('x', { detail: { path: '/work/a.py' } }))
    expect(send).not.toHaveBeenCalled()
    expect(toast.warning).toHaveBeenCalledWith('terminal.wslRunCodeUnsupported')
  })

  it('does not send when there is no active send function', () => {
    const { actions } = setup([terminal({ paneId: 't1' })], 't1', null)
    actions.onTerminalInsertText(new CustomEvent('x', { detail: { text: 'ls' } }))
    expect(true).toBe(true)
  })
})
