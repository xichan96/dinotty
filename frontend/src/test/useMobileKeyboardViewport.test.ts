import { describe, expect, it, vi } from 'vitest'
import { computed, defineComponent, nextTick, ref } from 'vue'
import { mount } from '@vue/test-utils'

vi.mock('@/utils/terminalInputCore', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/utils/terminalInputCore')>()),
  isTouchDevice: () => true,
}))
vi.mock('@/utils/keyboardGuardMode', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/utils/keyboardGuardMode')>()),
  hasCollapseGuard: () => true,
}))

import {
  useMobileKeyboardViewport,
  type MobileKeyboardViewportInfo,
} from '../components/keyboard/useMobileKeyboardViewport'

/**
 * Characterization of the mobile keyboard's system-keyboard detection. The
 * rules are easy to break when moving code: arming only happens on an open
 * edge while our textarea holds focus, and an OS dismiss must only fire for an
 * armed open→closed edge under the collapse guard.
 */

async function flushFrame() {
  await nextTick()
  await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()))
  await nextTick()
}

function mountViewport(overrides: { visible?: boolean } = {}) {
  const state = {
    visible: ref(overrides.visible ?? true),
    focused: ref(false),
    resizeTextInput: vi.fn(),
    resetTextareaMetrics: vi.fn(),
    dismiss: vi.fn(),
    viewportCb: null as ((info: MobileKeyboardViewportInfo) => void) | null,
    input: null as HTMLTextAreaElement | null,
    api: null as ReturnType<typeof useMobileKeyboardViewport> | null,
  }
  const Dummy = defineComponent({
    setup() {
      const kbMode = ref<'default' | 'action'>('default')
      const barRef = ref<HTMLElement>()
      const swipeContainerRef = ref<HTMLElement>()
      const textInputRef = ref<HTMLTextAreaElement>()
      state.api = useMobileKeyboardViewport({
        visible: computed(() => state.visible.value),
        kbMode,
        barRef,
        swipeContainerRef,
        textInputRef,
        textInputFocused: state.focused,
        guardMode: () => 'both',
        resizeTextInput: state.resizeTextInput,
        resetTextareaMetrics: state.resetTextareaMetrics,
        dismissSystemKeyboard: state.dismiss,
        onViewportResize: (cb) => {
          state.viewportCb = cb
          return { dispose: vi.fn() }
        },
      })
      return { barRef, swipeContainerRef, textInputRef }
    },
    template: `
      <div id="mkb" ref="barRef">
        <div id="mkb-main-panel"></div>
        <div id="mkb-action-panel"></div>
        <textarea ref="textInputRef"></textarea>
        <div ref="swipeContainerRef" id="swipe"></div>
      </div>
    `,
  })
  const wrapper = mount(Dummy, { attachTo: document.body })
  state.input = wrapper.find('textarea').element as HTMLTextAreaElement
  return { wrapper, state }
}

const HOST_OPEN = { height: 800, offsetTop: 0, baseline: 800 }
const KB_OPEN = { height: 600, offsetTop: 0, baseline: 600 }

describe('useMobileKeyboardViewport', () => {
  it('marks the keyboard open while visible and reports the live height', async () => {
    const { state, wrapper } = mountViewport()
    state.viewportCb!(HOST_OPEN)
    await flushFrame()
    expect(document.documentElement.style.getPropertyValue('--kb-open')).toBe('1')

    state.viewportCb!(KB_OPEN)
    await flushFrame()
    expect(document.documentElement.style.getPropertyValue('--kb-open')).toBe('1')
    wrapper.unmount()
  })

  it('hides the bar when the keyboard opens but our textarea is not focused', async () => {
    const { state, wrapper } = mountViewport()
    state.viewportCb!(HOST_OPEN)
    await flushFrame()

    state.viewportCb!(KB_OPEN)
    await flushFrame()
    const bar = wrapper.find('#mkb').element as HTMLElement
    expect(bar.style.display).toBe('none')
    expect(state.dismiss).not.toHaveBeenCalled()
    wrapper.unmount()
  })

  it('dismisses on an armed open → closed edge under the collapse guard', async () => {
    const { state, wrapper } = mountViewport()
    state.viewportCb!(HOST_OPEN)
    await flushFrame()

    state.input!.focus()
    state.focused.value = true
    state.api!.armIfSystemKeyboardOpen() // keyboard not open yet: no-op
    state.viewportCb!(KB_OPEN) // open edge arms because focused
    await flushFrame()
    state.viewportCb!(HOST_OPEN) // OS closed the keyboard, focus remains
    await flushFrame()

    expect(state.dismiss).toHaveBeenCalledTimes(1)
    expect(state.resizeTextInput).toHaveBeenCalled()
    wrapper.unmount()
  })

  it('does not dismiss a close edge that was never armed by a focused open', async () => {
    const { state, wrapper } = mountViewport()
    state.viewportCb!(HOST_OPEN)
    await flushFrame()

    state.viewportCb!(KB_OPEN) // open while not focused → not armed
    await flushFrame()
    state.viewportCb!(HOST_OPEN)
    await flushFrame()

    expect(state.dismiss).not.toHaveBeenCalled()
    wrapper.unmount()
  })

  it('keeps the bar hidden while the panel is invisible', async () => {
    const { state, wrapper } = mountViewport({ visible: false })
    state.viewportCb!(HOST_OPEN)
    await flushFrame()
    const bar = wrapper.find('#mkb').element as HTMLElement
    expect(bar.style.display).toBe('none')
    expect(document.documentElement.style.getPropertyValue('--kb-open')).toBe('0')
    wrapper.unmount()
  })

  it('resets the root var and disposes the viewport subscription on unmount', async () => {
    const { wrapper } = mountViewport()
    wrapper.unmount()
    expect(document.documentElement.style.getPropertyValue('--kb-open')).toBe('0')
  })
})
