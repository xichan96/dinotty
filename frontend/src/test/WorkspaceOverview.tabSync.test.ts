import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { h, nextTick } from 'vue'
import { createPinia, setActivePinia } from 'pinia'
import { enableAutoUnmount, mount } from '@vue/test-utils'

enableAutoUnmount(afterEach)

vi.mock('motion-v', () => {
  const container = (name: string) => ({
    name,
    inheritAttrs: true,
    setup(_props: any, { slots, attrs }: any) {
      return () => h('div', { ...attrs, class: [name, attrs.class] }, slots.default?.())
    },
  })
  return {
    Motion: container('Motion'),
    AnimatePresence: {
      name: 'AnimatePresence',
      props: ['mode'],
      setup(_props: any, { slots }: any) {
        return () => slots.default?.()
      },
    },
  }
})

const hoisted = vi.hoisted(() => ({
  invoke: vi.fn().mockResolvedValue([]),
  sendMcOp: vi.fn(),
  mc: null as any,
  toggleServerPicker: vi.fn(),
  closeServerPicker: vi.fn(),
}))

vi.mock('../composables/app/useTransport', () => ({
  isTauri: () => false,
  tauriInvoke: hoisted.invoke,
}))

vi.mock('../composables/layout/useMissionControlState', async () => {
  const { reactive } = await import('vue')
  hoisted.mc = reactive({
    open: true,
    selectedWorkspaceId: 'alpha',
    selectedTabId: null,
    selectedTabTitle: null,
  })
  return {
    useMissionControlState: () => hoisted.mc,
    sendMcOp: hoisted.sendMcOp,
  }
})

vi.mock('../composables/app/useAppCore', async () => {
  const { ref } = await import('vue')
  return {
    serverPickerOpen: ref(false),
    toggleServerPicker: hoisted.toggleServerPicker,
    closeServerPicker: hoisted.closeServerPicker,
  }
})

vi.mock('../composables/ui/useConfirm', () => ({ uiConfirm: vi.fn() }))

import WorkspaceOverview from '../components/overview/WorkspaceOverview.vue'
import { useWorkspaces } from '../composables/workspace/useWorkspaces'
import { useSessionStore } from '../stores/sessionStore'
import { useUiStore } from '../stores/uiStore'
import type { TerminalTab } from '../types/pane'

function terminalTab(paneId: string, cwd: string): TerminalTab {
  return {
    type: 'terminal',
    paneId,
    layout: { type: 'leaf', paneId, title: paneId, ratio: 1, zoomed: false, cwd },
    activePaneId: paneId,
    paneMru: [paneId],
    broadcastMode: false,
    broadcastActivity: 0,
    cwd,
  }
}

function wait(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms))
}

beforeEach(() => {
  vi.clearAllMocks()
  setActivePinia(createPinia())
  hoisted.mc.selectedWorkspaceId = 'alpha'
  useWorkspaces().workspaces.value = [{ id: 'alpha', name: 'Alpha', path: '/alpha', order: 0 }]
  useUiStore().syncConnected = true
})

describe('WorkspaceOverview - card snapshot stays in sync with tabs', () => {
  it('refreshes cards when a tab_list resync swaps tabs with the same count', async () => {
    const session = useSessionStore()
    session.setTabs([terminalTab('old-1', '/alpha/a'), terminalTab('old-2', '/alpha/b')])

    const wrapper = mount(WorkspaceOverview, {
      props: {
        visible: true,
        activePaneId: 'old-1',
        termRefs: {},
        indicators: {},
      } as any,
      attachTo: document.body,
    })
    await wait(20)
    await nextTick()
    expect(wrapper.findAll('.mc-card-title')).toHaveLength(2)

    // A reconnect `tab_list` replaces the tab set without changing its length.
    session.setTabs([terminalTab('new-1', '/alpha/a'), terminalTab('new-2', '/alpha/b')])
    await wait(200)
    await nextTick()

    expect(wrapper.find('.mc-ws-count').text()).toBe('2')
    expect(wrapper.findAll('.mc-card-title').map((el) => el.text())).toEqual(['new-1', 'new-2'])
  })

  it('renders cards for tabs with non-terminal panes registered in termRefs', async () => {
    const session = useSessionStore()
    const tab = terminalTab('tab-files', '/alpha/a')
    tab.layout = {
      type: 'split',
      id: 'split-1',
      direction: 'horizontal',
      ratios: [0.5, 0.5],
      children: [
        { type: 'leaf', paneId: 'term-1', title: 'term-1', ratio: 0.5, zoomed: false },
        {
          type: 'leaf',
          kind: 'files',
          paneId: 'files-1',
          title: 'files',
          ratio: 0.5,
          zoomed: false,
          path: '/alpha',
        },
      ],
    }
    tab.activePaneId = 'files-1'
    session.setTabs([tab])

    const wrapper = mount(WorkspaceOverview, {
      props: {
        visible: true,
        activePaneId: 'tab-files',
        // PaneContent registers every leaf kind into termRefs; only terminal
        // panes expose getTerminal().
        termRefs: { 'files-1': { paneId: 'files-1' } },
        indicators: {},
      } as any,
      attachTo: document.body,
    })
    await wait(20)
    await nextTick()

    expect(wrapper.find('.mc-ws-count').text()).toBe('1')
    expect(wrapper.findAll('.mc-card-title').map((el) => el.text())).toEqual(['files'])
  })
})
