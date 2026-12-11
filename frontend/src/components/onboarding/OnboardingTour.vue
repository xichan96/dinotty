<template>
  <Teleport to="body">
    <div v-if="visible && step" class="onboarding-root">
      <div class="onboarding-spot" :style="spotStyle"></div>

      <div ref="tipRef" class="onboarding-tip" :style="tipStyle" :data-arrow="arrow">
        <div class="onboarding-head">
          <span class="onboarding-progress">{{ progressLabel }}</span>
          <button type="button" class="onboarding-skip" @click="skip">
            {{ t('onboarding.skip') }}
          </button>
        </div>
        <div class="onboarding-title">{{ t(step.titleKey) }}</div>
        <div class="onboarding-body">{{ t(step.bodyKey) }}</div>
        <div class="onboarding-foot">
          <span class="onboarding-hint">{{ hintLabel }}</span>
          <button v-if="showNext" type="button" class="onboarding-next" @click="handleNext">
            {{ isLast ? t('onboarding.done') : t('onboarding.next') }}
          </button>
        </div>
      </div>

      <div v-if="showHand" class="onboarding-hand" :style="handStyle">
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path
            d="M5 3 19 11 12.2 12.4 9.4 19.3 5 3Z"
            fill="var(--fg-bright)"
            stroke="var(--bg)"
            stroke-width="1.3"
            stroke-linejoin="round"
          />
        </svg>
      </div>
    </div>
  </Teleport>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useToast } from 'vue-toastification'
import { useI18n } from '../../composables/settings/useI18n'
import {
  useOnboardingTour,
  type OnboardingStep,
} from '../../composables/onboarding/useOnboardingTour'
import { useSessionStore } from '../../stores/sessionStore'
import { useUiStore } from '../../stores/uiStore'

const { t } = useI18n()
const toast = useToast()
const session = useSessionStore()
const ui = useUiStore()
const {
  visible,
  stepIndex,
  steps,
  currentStep: step,
  next,
  skip,
  maybeAutoStart,
} = useOnboardingTour()

// The first-run tour needs the authenticated shell and at least one tab (its
// first step points at the terminal). It is a no-op on later launches.
watch(
  [
    () => ui.authenticated,
    () => ui.authProbe,
    () => session.tabs.length,
    () => session.activePaneId,
  ],
  ([authenticatedNow, authProbeNow, , activeId]) => {
    const active = session.tabs.find((tab) => tab.paneId === activeId)
    if (authenticatedNow && authProbeNow === 'done' && active?.type === 'terminal') {
      maybeAutoStart()
    }
  },
  { immediate: true }
)

const tipRef = ref<HTMLElement | null>(null)
const targetEl = ref<HTMLElement | null>(null)
const spotStyle = ref<Record<string, string>>({ display: 'none' })
const tipStyle = ref<Record<string, string>>({ display: 'none' })
const handStyle = ref<Record<string, string>>({ display: 'none' })
const arrow = ref<'top' | 'bottom' | 'left' | 'right' | 'none'>('none')
const arrowPos = ref('50%')
const targetResolved = ref(false)

const isLast = computed(() => stepIndex.value >= steps.value.length - 1)
const progressLabel = computed(() =>
  t('onboarding.progress', {
    current: stepIndex.value + 1,
    total: Math.max(steps.value.length, 1),
  })
)
const showNext = computed(
  () => step.value?.advance === 'manual' || (targetResolved.value && targetEl.value === null)
)
const showHand = computed(() => targetEl.value !== null && step.value?.advance !== 'manual')
const hintLabel = computed(() => {
  const current = step.value
  if (!current) return ''
  if (!targetResolved.value) return t('onboarding.hint.waiting')
  if (targetEl.value === null) return t('onboarding.hint.missing')
  if (current.advance === 'contextmenu') return t('onboarding.hint.contextmenu')
  if (current.advance === 'click') return t('onboarding.hint.click')
  return t('onboarding.hint.manual')
})

const TARGET_TIMEOUT_MS = 5000
const MEASURE_INTERVAL_MS = 250

let generation = 0
let disposeAdvance: (() => void) | null = null
let observer: ResizeObserver | null = null
let measureTimer: number | null = null
let advanceTimer: number | null = null
let advanceLockedUntil = 0

function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(value, max))
}

function findTarget(current: OnboardingStep): HTMLElement | null {
  const selector = current.selector()
  if (!selector) return null
  return (
    Array.from(document.querySelectorAll<HTMLElement>(selector)).find(
      (element) => element.getClientRects().length > 0
    ) ?? null
  )
}

async function resolveTarget(current: OnboardingStep, gen: number): Promise<HTMLElement | null> {
  const deadline = Date.now() + TARGET_TIMEOUT_MS
  while (gen === generation && visible.value) {
    const element = findTarget(current)
    if (element) return element
    if (Date.now() > deadline) return null
    await new Promise((resolve) => setTimeout(resolve, 100))
  }
  return null
}

function stopStep(): void {
  generation += 1
  disposeAdvance?.()
  disposeAdvance = null
  observer?.disconnect()
  observer = null
  if (measureTimer !== null) {
    clearInterval(measureTimer)
    measureTimer = null
  }
  if (advanceTimer !== null) {
    clearTimeout(advanceTimer)
    advanceTimer = null
  }
}

function hideOverlay(): void {
  spotStyle.value = { display: 'none' }
  tipStyle.value = { display: 'none' }
  arrow.value = 'none'
}

function centerTip(): void {
  nextTick(() => {
    const tip = tipRef.value
    if (!tip) return
    const left = Math.max(12, (window.innerWidth - tip.offsetWidth) / 2)
    const top = Math.max(12, (window.innerHeight - tip.offsetHeight) / 2)
    tipStyle.value = { display: 'block', left: `${left}px`, top: `${top}px` }
  })
}

function measure(): void {
  const element = targetEl.value
  const current = step.value
  if (!element || !current || !visible.value) return

  // A menu or popover can close without the user picking the highlighted item.
  // Drop the spotlight and surface the tooltip's Next fallback instead of
  // pointing at a detached node.
  if (!element.isConnected) {
    targetEl.value = null
    spotStyle.value = { display: 'none' }
    return
  }

  const rect = element.getBoundingClientRect()
  const pad = 4
  spotStyle.value = {
    display: 'block',
    left: `${rect.left - pad}px`,
    top: `${rect.top - pad}px`,
    width: `${Math.max(rect.width + pad * 2, 8)}px`,
    height: `${Math.max(rect.height + pad * 2, 8)}px`,
  }

  nextTick(() => {
    const tip = tipRef.value
    if (!tip) return
    const tw = tip.offsetWidth
    const th = tip.offsetHeight
    const vw = window.innerWidth
    const vh = window.innerHeight
    const gap = 14
    const margin = 12
    let left = 0
    let top = 0
    let nextArrow: typeof arrow.value = 'none'

    switch (current.placement) {
      case 'center':
        left = (vw - tw) / 2
        top = vh - th - 92
        break
      case 'bottom':
        left = rect.left + rect.width / 2 - tw / 2
        top = rect.bottom + gap
        nextArrow = 'top'
        if (top + th > vh - margin) {
          top = rect.top - th - gap
          nextArrow = 'bottom'
        }
        break
      case 'top':
        left = rect.left + rect.width / 2 - tw / 2
        top = rect.top - th - gap
        nextArrow = 'bottom'
        if (top < margin) {
          top = rect.bottom + gap
          nextArrow = 'top'
        }
        break
      case 'right':
        left = rect.right + gap
        top = rect.top + rect.height / 2 - th / 2
        nextArrow = 'left'
        if (left + tw > vw - margin) {
          left = rect.left - tw - gap
          nextArrow = 'right'
        }
        break
      case 'left':
        left = rect.left - tw - gap
        top = rect.top + rect.height / 2 - th / 2
        nextArrow = 'right'
        if (left < margin) {
          left = rect.right + gap
          nextArrow = 'left'
        }
        break
    }

    left = clamp(left, margin, Math.max(margin, vw - tw - margin))
    top = clamp(top, margin, Math.max(margin, vh - th - margin))

    if (nextArrow === 'top' || nextArrow === 'bottom') {
      arrowPos.value = `${clamp(rect.left + rect.width / 2 - left, 18, Math.max(18, tw - 18))}px`
    } else if (nextArrow === 'left' || nextArrow === 'right') {
      arrowPos.value = `${clamp(rect.top + rect.height / 2 - top, 18, Math.max(18, th - 18))}px`
    } else {
      arrowPos.value = '50%'
    }
    arrow.value = nextArrow
    tipStyle.value = {
      display: 'block',
      left: `${left}px`,
      top: `${top}px`,
      '--onboarding-arrow': arrowPos.value,
    }

    const handX =
      current.placement === 'center'
        ? rect.left + rect.width / 2 - 8
        : Math.min(rect.right - 8, vw - 36)
    const handY =
      current.placement === 'center'
        ? rect.top + rect.height / 2 - 6
        : Math.min(rect.bottom - 8, vh - 30)
    handStyle.value = { left: `${handX}px`, top: `${handY}px`, display: 'block' }
  })
}

function scheduleAdvance(delay: number, gen: number, onDone?: () => void): void {
  const now = Date.now()
  if (advanceTimer !== null || now < advanceLockedUntil) return
  advanceLockedUntil = now + 300
  const stepId = step.value?.id
  advanceTimer = window.setTimeout(() => {
    advanceTimer = null
    if (gen !== generation || !visible.value || step.value?.id !== stepId) return
    next()
    onDone?.()
  }, delay)
}

function attachAdvance(element: HTMLElement, current: OnboardingStep, gen: number): void {
  if (current.advance === 'manual') return
  const eventName = current.advance === 'contextmenu' ? 'contextmenu' : 'click'
  const delay = current.advance === 'contextmenu' ? 180 : 90
  const handler = () => scheduleAdvance(delay, gen)
  element.addEventListener(eventName, handler, true)
  disposeAdvance = () => element.removeEventListener(eventName, handler, true)
}

function observeTarget(element: HTMLElement): void {
  if (typeof ResizeObserver === 'undefined') return
  observer = new ResizeObserver(() => measure())
  observer.observe(element)
}

async function activate(): Promise<void> {
  stopStep()
  hideOverlay()
  targetResolved.value = false
  const current = step.value
  if (!current || !visible.value) return

  current.prepare?.()
  const gen = generation
  const element = await resolveTarget(current, gen)
  if (gen !== generation || !visible.value) return
  targetResolved.value = true

  if (!element) {
    targetEl.value = null
    if (current.optional) {
      next()
      return
    }
    centerTip()
    return
  }

  targetEl.value = element
  const rect = element.getBoundingClientRect()
  if (rect.top < 8 || rect.bottom > window.innerHeight - 8) {
    element.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  }
  await nextTick()
  attachAdvance(element, current, gen)
  observeTarget(element)
  measure()
  measureTimer = window.setInterval(measure, MEASURE_INTERVAL_MS)
}

function handleNext(): void {
  const completed = isLast.value
  scheduleAdvance(0, generation, () => {
    if (completed) {
      toast.info(t('onboarding.completedToast'), { timeout: 5000 })
    }
  })
}

function onViewportChange(): void {
  if (visible.value) measure()
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape' && visible.value) {
    event.preventDefault()
    event.stopPropagation()
    skip()
  }
}

watch(
  [visible, stepIndex],
  () => {
    if (visible.value) {
      void activate()
    } else {
      stopStep()
      targetEl.value = null
      hideOverlay()
    }
  },
  { immediate: true, flush: 'post' }
)

onMounted(() => {
  window.addEventListener('resize', onViewportChange)
  window.addEventListener('scroll', onViewportChange, true)
  document.addEventListener('keydown', onKeydown, true)
})

onBeforeUnmount(() => {
  stopStep()
  window.removeEventListener('resize', onViewportChange)
  window.removeEventListener('scroll', onViewportChange, true)
  document.removeEventListener('keydown', onKeydown, true)
})
</script>

<style scoped>
.onboarding-root {
  position: fixed;
  inset: 0;
  z-index: 10000;
  pointer-events: none;
  font-family: inherit;
}

.onboarding-spot {
  position: fixed;
  pointer-events: none;
  border-radius: 10px;
  border: 2px solid var(--accent);
  box-shadow:
    0 0 0 9999px rgba(0, 0, 0, 0.56),
    0 0 22px rgba(0, 0, 0, 0.35);
  transition:
    left 0.2s ease,
    top 0.2s ease,
    width 0.2s ease,
    height 0.2s ease;
}

.onboarding-spot::after {
  content: '';
  position: absolute;
  inset: -7px;
  border-radius: 15px;
  border: 1px solid var(--accent);
  opacity: 0.55;
  animation: onboarding-ring 1.8s ease-out infinite;
}

@keyframes onboarding-ring {
  0% {
    opacity: 0.55;
    transform: scale(0.985);
  }
  100% {
    opacity: 0;
    transform: scale(1.06);
  }
}

.onboarding-tip {
  position: fixed;
  width: 330px;
  max-width: calc(100vw - 24px);
  padding: 13px 15px 11px;
  border-radius: 11px;
  border: 1px solid var(--border);
  background: var(--bg-surface);
  color: var(--fg);
  box-shadow: 0 18px 48px rgba(0, 0, 0, 0.45);
  pointer-events: auto;
  font-size: 12px;
  line-height: 1.55;
}

.onboarding-tip::after {
  content: '';
  position: absolute;
  width: 12px;
  height: 12px;
  background: var(--bg-surface);
  transform: rotate(45deg);
}

.onboarding-tip[data-arrow='top']::after {
  top: -7px;
  left: var(--onboarding-arrow, 50%);
  margin-left: -6px;
  border-left: 1px solid var(--border);
  border-top: 1px solid var(--border);
}

.onboarding-tip[data-arrow='bottom']::after {
  bottom: -7px;
  left: var(--onboarding-arrow, 50%);
  margin-left: -6px;
  border-right: 1px solid var(--border);
  border-bottom: 1px solid var(--border);
}

.onboarding-tip[data-arrow='left']::after {
  left: -7px;
  top: var(--onboarding-arrow, 50%);
  margin-top: -6px;
  border-left: 1px solid var(--border);
  border-bottom: 1px solid var(--border);
}

.onboarding-tip[data-arrow='right']::after {
  right: -7px;
  top: var(--onboarding-arrow, 50%);
  margin-top: -6px;
  border-right: 1px solid var(--border);
  border-top: 1px solid var(--border);
}

.onboarding-tip[data-arrow='none']::after {
  display: none;
}

.onboarding-head {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 7px;
}

.onboarding-progress {
  font-family: var(--font-mono, ui-monospace, monospace);
  font-size: 10px;
  letter-spacing: 0.04em;
  color: var(--fg-muted);
}

.onboarding-skip {
  margin-left: auto;
  padding: 2px 4px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--fg-muted);
  font: inherit;
  font-size: 10.5px;
  cursor: pointer;
}

.onboarding-skip:hover {
  color: var(--fg-bright);
  text-decoration: underline;
}

.onboarding-title {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--fg-bright);
}

.onboarding-body {
  margin-top: 4px;
  font-size: 12px;
  color: var(--fg-muted);
}

.onboarding-foot {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-top: 11px;
  padding-top: 9px;
  border-top: 1px solid var(--border);
}

.onboarding-hint {
  font-size: 10.5px;
  color: var(--fg-muted);
}

.onboarding-next {
  margin-left: auto;
  padding: 5px 13px;
  border: 1px solid var(--accent);
  border-radius: 6px;
  background: var(--accent);
  color: var(--fg-inverse, #fff);
  font: inherit;
  font-size: 11.5px;
  font-weight: 550;
  cursor: pointer;
}

.onboarding-next:hover {
  filter: brightness(1.08);
}

.onboarding-hand {
  position: fixed;
  pointer-events: none;
  width: 22px;
  height: 22px;
  color: #fff;
  filter: drop-shadow(0 2px 4px rgba(0, 0, 0, 0.6));
  animation: onboarding-bob 1.35s ease-in-out infinite;
}

.onboarding-hand svg {
  width: 22px;
  height: 22px;
}

@keyframes onboarding-bob {
  0%,
  100% {
    transform: translateY(0);
  }
  50% {
    transform: translateY(3px);
  }
}
</style>
