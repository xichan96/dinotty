import { mount } from '@vue/test-utils'
import { describe, expect, it, vi } from 'vitest'

vi.mock('../utils/clipboard', () => ({ copyToClipboard: vi.fn().mockResolvedValue(undefined) }))
vi.mock('vue-toastification', () => ({
  useToast: () => ({ success: vi.fn() }),
  POSITION: { BOTTOM_CENTER: 'bottom-center' },
}))

import PaneHeader from '../components/split/PaneHeader.vue'
import { copyToClipboard } from '../utils/clipboard'

function mountHeader() {
  return mount(PaneHeader, {
    props: {
      paneId: 'pane-7',
      tabId: 'tab-1',
      title: 'Terminal',
      isActive: true,
    },
    attachTo: document.body,
  })
}

describe('PaneHeader context menu', () => {
  it('offers Copy pane ID and writes the pane id to the clipboard', async () => {
    const wrapper = mountHeader()

    await wrapper.get('.pane-header').trigger('contextmenu', { clientX: 24, clientY: 16 })

    // ContextMenu teleports to <body>, outside the wrapper subtree.
    const item = document.querySelector<HTMLElement>('.ctx-item')
    expect(item?.textContent).toBe('Copy pane ID')

    item?.click()
    await Promise.resolve()

    expect(copyToClipboard).toHaveBeenCalledWith('pane-7')
    wrapper.unmount()
  })
})
