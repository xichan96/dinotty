import { nextTick, onBeforeUnmount, onMounted, watch, type ComputedRef, type Ref } from 'vue'
import {
  observeSwipePanelHeightTargets,
  resolveSwipePanelHeight,
} from '@/composables/layout/useSwipePanel'
import { hasCollapseGuard, type KeyboardGuardMode } from '@/utils/keyboardGuardMode'
import { isTouchDevice } from '@/utils/terminalInputCore'

export interface MobileKeyboardViewportInfo {
  height: number
  offsetTop: number
  baseline: number
}

/**
 * Swipe-panel sizing and system-keyboard detection for the mobile keyboard.
 *
 * Owns the `visualViewport` subscription, the ResizeObserver on the bar, and
 * the `--kb-open` / `--sys-kb-height` root vars. The detection rules are
 * subtle (iPad Stage Manager, caret pan, iOS accessory-bar dismiss), so they
 * are kept together here rather than in the component's setup body.
 */
export function useMobileKeyboardViewport(opts: {
  visible: ComputedRef<boolean>
  kbMode: Ref<'default' | 'action'>
  barRef: Ref<HTMLElement | undefined>
  swipeContainerRef: Ref<HTMLElement | undefined>
  textInputRef: Ref<HTMLTextAreaElement | undefined>
  textInputFocused: Ref<boolean>
  guardMode: () => KeyboardGuardMode
  resizeTextInput: () => void
  resetTextareaMetrics: () => void
  dismissSystemKeyboard: () => void
  onViewportResize: (cb: (info: MobileKeyboardViewportInfo) => void) => { dispose(): void }
}) {
  const { visible, kbMode, barRef, swipeContainerRef, textInputRef, textInputFocused } = opts

  let updateHeightRaf = 0
  function applyHeight() {
    // The reservation band is host-owned (keyboard-plugin-design.md §三 D, Phase 2):
    // the host measures this root with a ResizeObserver and writes --mkb-height.
    // This plugin only resolves its own swipe-panel height so the root's rendered
    // height (and therefore the reported band) is correct.
    if (!barRef.value) return
    const mainPanel = barRef.value.querySelector('#mkb-main-panel') as HTMLElement | null
    const actionPanel = barRef.value.querySelector('#mkb-action-panel') as HTMLElement | null
    if (swipeContainerRef.value) {
      const mainH = mainPanel ? mainPanel.scrollHeight : 0
      const actionH = actionPanel ? actionPanel.scrollHeight : 0
      swipeContainerRef.value.style.height = `${resolveSwipePanelHeight(kbMode.value, mainH, actionH)}px`
    }
  }
  function updateHeight() {
    // Debounce via rAF: visualViewport fires both 'resize' and 'scroll' in rapid
    // succession on Windows when the keyboard opens/closes, which would otherwise
    // apply the swipe-panel height twice in one frame.
    cancelAnimationFrame(updateHeightRaf)
    updateHeightRaf = requestAnimationFrame(applyHeight)
  }

  // Viewport listener for system keyboard detection
  let naturalVH = 0
  let sysKbOpen = false
  // Armed only by a system-keyboard OPEN edge observed while our own text input holds
  // focus. A bare `sysKbOpen` transition is not enough to conclude "the user dismissed
  // the keyboard": iPad Stage Manager, split-view drags and window resizes shrink the
  // visual viewport past the 120px threshold too, and their restore would otherwise
  // read as a dismissal. Cleared on every close edge and on orientation change.
  let sysKbArmed = false

  // Root CSS vars are shared by several writers, so compare against the live
  // value rather than a local cache: a redundant documentElement style write
  // invalidates style for the whole app, and the phone IME fires visualViewport
  // events (resize + scroll) for every frame of its show/park animation.
  function setRootVar(name: string, value: string) {
    const root = document.documentElement
    if (root.style.getPropertyValue(name) !== value) root.style.setProperty(name, value)
  }

  // Coalesce viewport events to one layout pass per frame. iOS emits resize and
  // scroll back-to-back while the caret is panned; handling each one ran the
  // textarea measure/resize and the bar move again. Only the last sample in a
  // frame matters for the resulting state.
  let viewportFrame = 0
  let pendingViewport: MobileKeyboardViewportInfo | null = null

  function onViewportChange(info: MobileKeyboardViewportInfo) {
    pendingViewport = info
    if (viewportFrame) return
    viewportFrame = requestAnimationFrame(() => {
      viewportFrame = 0
      const next = pendingViewport
      pendingViewport = null
      if (next) applyViewportChange(next)
    })
  }

  function applyViewportChange(info: MobileKeyboardViewportInfo) {
    const vh = info.height
    if (vh > naturalVH) naturalVH = vh
    // Pan-compensated inset: while WebKit's caret pan (offsetTop > 0) is active,
    // the pan-invariant --sys-kb-height leaves the fixed bar short of the keyboard
    // top and the input ends up unreachable on iPhone. Anchor to the visual
    // viewport's live bottom edge instead.
    const off = info.baseline - (info.offsetTop + vh)
    const wasSysKbOpen = sysKbOpen
    sysKbOpen = naturalVH - vh > 120
    if (sysKbOpen && !wasSysKbOpen) sysKbArmed = textInputFocused.value
    setRootVar('--kb-open', sysKbOpen || visible.value ? '1' : '0')
    if (barRef.value) {
      if (!visible.value) {
        barRef.value.style.display = 'none'
      } else if (sysKbOpen && textInputFocused.value) {
        // System keyboard open with our input focused: show bar, hide panels via v-show
        barRef.value.style.display = ''
      } else if (sysKbOpen) {
        barRef.value.style.display = 'none'
      } else {
        barRef.value.style.display = ''
      }
      if (!sysKbOpen || textInputFocused.value) {
        const bottom = `${Math.max(0, off)}px`
        if (barRef.value.style.bottom !== bottom) barRef.value.style.bottom = bottom
      }
    }
    if (textInputFocused.value) opts.resizeTextInput()
    updateHeight()
    // iOS owns dismiss affordances the page cannot intercept: Safari's keyboard-down
    // button in the input accessory bar, and the Done check in the standalone-PWA
    // accessory bar. Both hide the system keyboard while leaving our textarea
    // focused, which strands the UI in typing mode — toolbar shown, shortcut
    // keyboard hidden, no keyboard at all — and, with the sticky typing guard on,
    // the terminal cannot take focus either, so there is no way back. Detect the
    // outcome instead of the button: on an ARMED open→closed edge with our input
    // still holding focus, run the same path our own dismiss button runs, landing
    // on the shortcut keyboard. Guarding on activeElement keeps this from
    // double-firing after our own button, which has already blurred by then.
    // Touch + collapse-guard gated: this is a behaviour the guard introduces, so
    // desktop and the off / open_only modes must never reach it.
    const dismissedByOS = wasSysKbOpen && !sysKbOpen && sysKbArmed
    if (!sysKbOpen) sysKbArmed = false
    if (
      dismissedByOS &&
      isTouchDevice() &&
      hasCollapseGuard(opts.guardMode()) &&
      textInputFocused.value &&
      document.activeElement === textInputRef.value
    ) {
      opts.dismissSystemKeyboard()
    }
  }

  let roAf = 0
  let resizeObserver: ResizeObserver | null = null
  let viewportSub: { dispose(): void } | null = null
  function onOrientationChange() {
    opts.resetTextareaMetrics()
    // Disarm SYNCHRONOUSLY: the viewport resize events that a rotation fires arrive
    // before the 300ms baseline reset below, and against the stale naturalVH a
    // height change can look like an iOS dismissal. Clearing the arming now means
    // no dismiss can fire during the rotation window; the timeout re-establishes
    // the baseline once the new orientation settles.
    sysKbArmed = false
    setTimeout(() => {
      naturalVH = window.visualViewport?.height ?? naturalVH
      // The baseline just moved, so any pending open-edge arming is stale.
      sysKbOpen = false
      sysKbArmed = false
      if (textInputFocused.value) opts.resizeTextInput()
      updateHeight()
    }, 300)
  }

  /** Arm iOS-dismiss detection when focus moves in while the system keyboard is
   *  already open (no fresh open edge will be observed). */
  function armIfSystemKeyboardOpen() {
    if (sysKbOpen) sysKbArmed = true
  }

  watch(visible, (v) => {
    setRootVar('--kb-open', v || sysKbOpen ? '1' : '0')
    nextTick(applyHeight)
  })

  onMounted(() => {
    naturalVH = window.visualViewport?.height ?? 0
    viewportSub = opts.onViewportResize(onViewportChange)
    window.addEventListener('orientationchange', onOrientationChange)

    if (barRef.value) {
      resizeObserver = new ResizeObserver(() => {
        cancelAnimationFrame(roAf)
        roAf = requestAnimationFrame(() => updateHeight())
      })
      observeSwipePanelHeightTargets(resizeObserver, barRef.value)
    }
  })

  onBeforeUnmount(() => {
    viewportSub?.dispose()
    viewportSub = null
    if (viewportFrame) {
      cancelAnimationFrame(viewportFrame)
      viewportFrame = 0
    }
    pendingViewport = null
    window.removeEventListener('orientationchange', onOrientationChange)
    resizeObserver?.disconnect()
    setRootVar('--kb-open', '0')
  })

  return { applyHeight, updateHeight, setRootVar, armIfSystemKeyboardOpen }
}
