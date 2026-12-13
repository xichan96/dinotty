import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, type VueWrapper } from '@vue/test-utils'
import { defineComponent, h, nextTick } from 'vue'

// The dialog lifts its bottom sheet by the visual-viewport inset while a text
// field is focused. This pins that behavior now that it lives on its own.
const mobile = vi.hoisted(() => ({ isMobile: true }))

vi.mock('../composables/ui/useIsMobile', async () => {
  const { computed } = await import('vue')
  return {
    useIsMobile: () => ({ isMobile: computed(() => mobile.isMobile) }),
    isTouchDevice: () => mobile.isMobile,
  }
})

import { useMobileKeyboardInset } from '../composables/keyboard/useMobileKeyboardInset'

class FakeVisualViewport extends EventTarget {
  height = 800
  offsetTop = 0
}

let viewport: FakeVisualViewport
let input: HTMLInputElement
let wrapper: VueWrapper

function mountHost() {
  const Host = defineComponent({
    setup() {
      const { inset, reset } = useMobileKeyboardInset()
      return { inset, reset }
    },
    render() {
      return h('div', { class: 'inset' }, String(this.inset))
    },
  })
  return mount(Host, { attachTo: document.body })
}

function focusInput() {
  input.focus()
  input.dispatchEvent(new FocusEvent('focusin', { bubbles: true }))
}

function inset(): string {
  return wrapper.find('.inset').text()
}

beforeEach(() => {
  mobile.isMobile = true
  viewport = new FakeVisualViewport()
  Object.defineProperty(window, 'visualViewport', {
    value: viewport,
    configurable: true,
    writable: true,
  })
  Object.defineProperty(window, 'innerHeight', {
    value: 800,
    configurable: true,
    writable: true,
  })
  input = document.createElement('input')
  document.body.appendChild(input)
  wrapper = mountHost()
})

afterEach(() => {
  wrapper.unmount()
  input.remove()
  vi.useRealTimers()
})

describe('useMobileKeyboardInset', () => {
  it('lifts by the part of the layout viewport the keyboard covers', async () => {
    viewport.height = 500
    focusInput()
    await nextTick()

    expect(inset()).toBe('300')
  })

  it('stays at zero on desktop, where the keyboard is not the layout viewport', async () => {
    mobile.isMobile = false
    viewport.height = 500
    focusInput()
    await nextTick()

    expect(inset()).toBe('0')
  })

  it('follows the visual viewport while the field keeps focus', async () => {
    viewport.height = 500
    focusInput()
    await nextTick()
    expect(inset()).toBe('300')

    viewport.height = 600
    viewport.dispatchEvent(new Event('resize'))
    await nextTick()
    expect(inset()).toBe('200')
  })

  it('holds the lift for one tap-length after focus leaves', async () => {
    vi.useFakeTimers()
    viewport.height = 500
    focusInput()
    await nextTick()
    expect(inset()).toBe('300')

    input.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))
    await nextTick()
    expect(inset()).toBe('300')

    vi.advanceTimersByTime(200)
    await nextTick()
    expect(inset()).toBe('0')
  })

  it('clears the lift when the sheet reopens', async () => {
    viewport.height = 500
    focusInput()
    await nextTick()
    expect(inset()).toBe('300')

    ;(wrapper.vm as unknown as { reset: () => void }).reset()
    await nextTick()
    expect(inset()).toBe('0')
  })
})
