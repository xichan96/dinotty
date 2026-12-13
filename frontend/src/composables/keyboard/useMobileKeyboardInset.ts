import { onBeforeUnmount, onMounted, ref } from 'vue'
import { useIsMobile } from '../ui/useIsMobile'

/**
 * Lifts a fixed bottom sheet above the soft keyboard.
 *
 * A fixed bottom sheet sits at the layout viewport's bottom, which on iOS is
 * *under* the keyboard. The inset is only computed while a text field owns
 * focus, so Safari's collapsing toolbars do not make the sheet drift upwards on
 * their own.
 */
export function useMobileKeyboardInset() {
  const { isMobile } = useIsMobile()
  const inset = ref(0)

  function isTextField(el: Element | null): boolean {
    return !!el && (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement)
  }

  let textFocused = false

  function update() {
    if (!isMobile.value || !textFocused || !isTextField(document.activeElement)) {
      inset.value = 0
      return
    }
    const viewport = window.visualViewport
    inset.value = viewport
      ? Math.max(0, Math.round(window.innerHeight - viewport.height - viewport.offsetTop))
      : 0
  }

  let focusOutTimer: number | undefined

  function onFocusIn(event: FocusEvent) {
    if (!isTextField(event.target as Element | null)) return
    window.clearTimeout(focusOutTimer)
    textFocused = true
    update()
  }

  function onFocusOut() {
    textFocused = false
    window.clearTimeout(focusOutTimer)
    // A tap on the save bar blurs the field before the click lands. Keeping the
    // sheet lifted for one tap-length means the button does not slide out from
    // under the finger.
    focusOutTimer = window.setTimeout(update, 200)
  }

  function onViewportChange() {
    if (textFocused) update()
  }

  /** Clear the inset when the sheet reopens. */
  function reset() {
    inset.value = 0
  }

  onMounted(() => {
    window.visualViewport?.addEventListener('resize', onViewportChange)
    window.visualViewport?.addEventListener('scroll', onViewportChange)
    document.addEventListener('focusin', onFocusIn)
    document.addEventListener('focusout', onFocusOut)
  })

  onBeforeUnmount(() => {
    window.clearTimeout(focusOutTimer)
    window.visualViewport?.removeEventListener('resize', onViewportChange)
    window.visualViewport?.removeEventListener('scroll', onViewportChange)
    document.removeEventListener('focusin', onFocusIn)
    document.removeEventListener('focusout', onFocusOut)
  })

  return { inset, reset }
}
