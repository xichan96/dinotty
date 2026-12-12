import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import Toast from 'vue-toastification'
import OnboardingTour from '../components/onboarding/OnboardingTour.vue'
import en from '../composables/i18n/en'
import zh from '../composables/i18n/zh'
import { ONBOARDING_STEPS } from '../composables/onboarding/onboardingSteps'
import {
  ONBOARDING_STORAGE_KEY,
  maybeAutoStartOnboardingTour,
  nextOnboardingStep,
  resetOnboardingTourForTests,
  skipOnboardingTour,
  startOnboardingTour,
  useOnboardingTour,
  type OnboardingStep,
} from '../composables/onboarding/useOnboardingTour'

const steps: OnboardingStep[] = [
  {
    id: 'one',
    titleKey: 'onboarding.step.terminal.title',
    bodyKey: 'onboarding.step.terminal.body',
    selector: () => '#one',
    advance: 'manual',
    placement: 'center',
  },
  {
    id: 'two',
    titleKey: 'onboarding.step.split.title',
    bodyKey: 'onboarding.step.split.body',
    selector: () => '#two',
    advance: 'manual',
    placement: 'center',
  },
]

/**
 * This Node/happy-dom combination does not expose `localStorage` (Node 26 logs
 * that it needs --localstorage-file). The tour is storage-backed, so give the
 * test a small in-memory implementation instead of skipping the assertions.
 */
function installStorage(): void {
  const existing = (window as unknown as { localStorage?: Storage }).localStorage
  if (existing) return
  const store = new Map<string, string>()
  const storage: Storage = {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => {
      store.set(key, String(value))
    },
    removeItem: (key: string) => {
      store.delete(key)
    },
    clear: () => {
      store.clear()
    },
    key: (index: number) => Array.from(store.keys())[index] ?? null,
    get length() {
      return store.size
    },
  }
  Object.defineProperty(window, 'localStorage', { configurable: true, value: storage })
}

function stored(): { autoStarted: boolean; completed: boolean } | null {
  const raw = window.localStorage.getItem(ONBOARDING_STORAGE_KEY)
  return raw ? (JSON.parse(raw) as { autoStarted: boolean; completed: boolean }) : null
}

function stubDesktopPointer(): void {
  if (typeof window.matchMedia !== 'function') return
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query: string) =>
      ({
        matches: false,
        media: query,
        onchange: null,
        addListener: () => {},
        removeListener: () => {},
        addEventListener: () => {},
        removeEventListener: () => {},
        dispatchEvent: () => false,
      }) as MediaQueryList
  )
}

beforeEach(() => {
  installStorage()
  resetOnboardingTourForTests()
  stubDesktopPointer()
  vi.useFakeTimers()
})

afterEach(() => {
  vi.useRealTimers()
  resetOnboardingTourForTests()
  vi.restoreAllMocks()
  document.body.innerHTML = ''
})

describe('onboarding copy', () => {
  it('keeps step ids unique and every title/body key localized', () => {
    const ids = ONBOARDING_STEPS.map((step) => step.id)
    expect(new Set(ids).size).toBe(ids.length)

    const enTable = en as Record<string, string>
    const zhTable = zh as Record<string, string>
    for (const step of ONBOARDING_STEPS) {
      expect(enTable[step.titleKey], step.titleKey).toBeTruthy()
      expect(enTable[step.bodyKey], step.bodyKey).toBeTruthy()
      expect(zhTable[step.titleKey], step.titleKey).toBeTruthy()
      expect(zhTable[step.bodyKey], step.bodyKey).toBeTruthy()
    }
  })
})

describe('onboarding tour state', () => {
  it('walks through the supplied steps and marks the tour complete', () => {
    const tour = useOnboardingTour()
    startOnboardingTour(steps)

    expect(tour.visible.value).toBe(true)
    expect(tour.steps.value.map((step) => step.id)).toEqual(['one', 'two'])
    expect(tour.stepIndex.value).toBe(0)

    nextOnboardingStep()
    expect(tour.stepIndex.value).toBe(1)

    nextOnboardingStep()
    expect(tour.visible.value).toBe(false)
    expect(stored()).toEqual({ autoStarted: true, completed: true })
  })

  it('marks a skipped tour complete so it does not auto-open again', () => {
    const tour = useOnboardingTour()
    startOnboardingTour(steps)
    skipOnboardingTour()

    expect(tour.visible.value).toBe(false)
    expect(stored()).toEqual({ autoStarted: true, completed: true })
  })

  it('auto-starts once the shell is mounted, then never again', () => {
    const tour = useOnboardingTour()
    const probe = document.createElement('div')
    probe.dataset.tour = 'settings'
    document.body.appendChild(probe)

    maybeAutoStartOnboardingTour()
    maybeAutoStartOnboardingTour()
    expect(tour.visible.value).toBe(false)

    vi.advanceTimersByTime(1500)
    expect(tour.visible.value).toBe(true)
    expect(stored()?.autoStarted).toBe(true)

    skipOnboardingTour()
    maybeAutoStartOnboardingTour()
    vi.advanceTimersByTime(1500)
    expect(tour.visible.value).toBe(false)
  })

  it('does not auto-start when the device has already seen or completed it', () => {
    const tour = useOnboardingTour()
    const probe = document.createElement('div')
    probe.dataset.tour = 'settings'
    document.body.appendChild(probe)
    window.localStorage.setItem(
      ONBOARDING_STORAGE_KEY,
      JSON.stringify({ autoStarted: true, completed: true })
    )

    maybeAutoStartOnboardingTour()
    vi.advanceTimersByTime(1500)

    expect(tour.visible.value).toBe(false)
  })

  it('allows a manual start after completion', () => {
    const tour = useOnboardingTour()
    window.localStorage.setItem(
      ONBOARDING_STORAGE_KEY,
      JSON.stringify({ autoStarted: true, completed: true })
    )

    startOnboardingTour(steps)

    expect(tour.visible.value).toBe(true)
    expect(tour.stepIndex.value).toBe(0)
  })

  it('renders the tooltip and advances when the highlighted control is clicked', async () => {
    const target = document.createElement('button')
    target.id = 'tour-target'
    target.textContent = 'target'
    document.body.appendChild(target)

    startOnboardingTour([
      {
        id: 'component',
        titleKey: 'onboarding.step.split.title',
        bodyKey: 'onboarding.step.split.body',
        selector: () => '#tour-target',
        advance: 'click',
        placement: 'bottom',
      },
    ])

    const wrapper = mount(OnboardingTour, {
      attachTo: document.body,
      global: { plugins: [createPinia(), Toast] },
    })
    await nextTick()
    await Promise.resolve()
    await nextTick()

    const tip = document.querySelector<HTMLElement>('.onboarding-tip')
    expect(tip).not.toBeNull()
    expect(tip?.textContent).toContain('Split the terminal')

    target.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    vi.advanceTimersByTime(120)
    await nextTick()

    expect(useOnboardingTour().visible.value).toBe(false)
    wrapper.unmount()
  })
})
