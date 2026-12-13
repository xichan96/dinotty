/** Shared step types; kept separate so step data and tour state do not cycle. */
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
