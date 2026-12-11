// First-run guided tour state.
//
// The tour is a per-device concern: one server can serve several browsers, so a
// completion flag belongs in localStorage, never in the server settings. The
// state is module-level (like `serverPickerOpen`) so the tour overlay, the
// command palette and Settings → About all act on the same instance without
// prop drilling.
import { computed, ref } from 'vue'
import { isTouchDevice } from '../ui/useIsMobile'
import { ONBOARDING_STEPS } from './onboardingSteps'

export type OnboardingAdvance = 'click' | 'contextmenu' | 'manual'
export type OnboardingPlacement = 'top' | 'bottom' | 'left' | 'right' | 'center'

export interface OnboardingStep {
  id: string
  titleKey: string
  bodyKey: string
  /** CSS selector for the control the tour points at. */
  selector: () => string | null
  advance: OnboardingAdvance
  placement: OnboardingPlacement
  /** Drop the step when the control is not present on this device. */
  optional?: boolean
  /** Runs before resolving the target, e.g. switch to a settings tab. */
  prepare?: () => void
}

export const ONBOARDING_STORAGE_KEY = 'dinotty_onboarding_v1'
const AUTO_START_DELAY_MS = 1200

interface StoredOnboardingState {
  autoStarted: boolean
  completed: boolean
}

const visible = ref(false)
const stepIndex = ref(0)
const steps = ref<OnboardingStep[]>([])
let autoStartTimer: ReturnType<typeof setTimeout> | null = null
let autoStartScheduled = false

function readStoredState(): StoredOnboardingState {
  if (typeof window === 'undefined') return { autoStarted: false, completed: false }
  try {
    const raw = window.localStorage.getItem(ONBOARDING_STORAGE_KEY)
    if (!raw) return { autoStarted: false, completed: false }
    const parsed = JSON.parse(raw) as Partial<StoredOnboardingState> | null
    return {
      autoStarted: parsed?.autoStarted === true,
      completed: parsed?.completed === true,
    }
  } catch {
    return { autoStarted: false, completed: false }
  }
}

function writeStoredState(next: StoredOnboardingState): void {
  if (typeof window === 'undefined') return
  try {
    window.localStorage.setItem(ONBOARDING_STORAGE_KEY, JSON.stringify(next))
  } catch {
    // Private mode / storage disabled: the tour still works for this page view.
  }
}

function markAutoStarted(): void {
  const stored = readStoredState()
  writeStoredState({ autoStarted: true, completed: stored.completed })
}

function markCompleted(): void {
  writeStoredState({ autoStarted: true, completed: true })
}

function hasVisibleTarget(step: OnboardingStep): boolean {
  const selector = step.selector()
  if (!selector || typeof document === 'undefined') return false
  return Array.from(document.querySelectorAll<HTMLElement>(selector)).some(
    (element) => element.getClientRects().length > 0
  )
}

/** Start the tour now. Manual entry points call this even after completion. */
export function startOnboardingTour(customSteps?: OnboardingStep[]): void {
  if (visible.value) return
  const source = customSteps ?? ONBOARDING_STEPS
  const available = source.filter((step) => !step.optional || hasVisibleTarget(step))
  if (available.length === 0) return
  steps.value = available
  stepIndex.value = 0
  visible.value = true
  markAutoStarted()
}

/**
 * Show the tour once on a new device, after the shell and its first tab are
 * mounted. Touch-first devices are skipped in this version: the tour's first
 * move is a right-click.
 */
export function maybeAutoStartOnboardingTour(): void {
  if (typeof window === 'undefined') return
  if (visible.value || autoStartScheduled) return
  if (isTouchDevice()) return
  const stored = readStoredState()
  if (stored.autoStarted || stored.completed) return

  autoStartScheduled = true
  autoStartTimer = setTimeout(() => {
    autoStartTimer = null
    const latest = readStoredState()
    if (visible.value || latest.autoStarted || latest.completed) return
    startOnboardingTour()
  }, AUTO_START_DELAY_MS)
}

export function nextOnboardingStep(): void {
  if (!visible.value) return
  if (stepIndex.value >= steps.value.length - 1) {
    finishOnboardingTour()
    return
  }
  stepIndex.value += 1
}

export function finishOnboardingTour(): void {
  visible.value = false
  markCompleted()
}

export function skipOnboardingTour(): void {
  visible.value = false
  markCompleted()
}

const currentStep = computed(() => steps.value[stepIndex.value] ?? null)

export function useOnboardingTour() {
  return {
    visible,
    stepIndex,
    steps,
    currentStep,
    start: startOnboardingTour,
    next: nextOnboardingStep,
    finish: finishOnboardingTour,
    skip: skipOnboardingTour,
    maybeAutoStart: maybeAutoStartOnboardingTour,
  }
}

/** Test-only reset of the module singleton and its stored flags. */
export function resetOnboardingTourForTests(): void {
  visible.value = false
  stepIndex.value = 0
  steps.value = []
  autoStartScheduled = false
  if (autoStartTimer) {
    clearTimeout(autoStartTimer)
    autoStartTimer = null
  }
  if (typeof window !== 'undefined') {
    try {
      window.localStorage.removeItem(ONBOARDING_STORAGE_KEY)
    } catch {
      // ignore
    }
  }
}
