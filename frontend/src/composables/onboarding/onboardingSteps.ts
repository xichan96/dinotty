import type { OnboardingStep } from './useOnboardingTour'

const sel = (selector: string) => () => selector

/** The settings panel mounts lazily; click the tab as soon as it exists. */
function clickWhenReady(selector: string, tries = 20): void {
  if (typeof document === 'undefined') return
  const element = document.querySelector<HTMLElement>(selector)
  if (element) {
    element.click()
    return
  }
  if (tries <= 0) return
  window.setTimeout(() => clickWhenReady(selector, tries - 1), 50)
}

/**
 * First-run tour steps, in the order they appear.
 *
 * Targets are stable `data-tour` hooks added at the control that performs the
 * action. Steps whose control only exists after an earlier click (context menu,
 * new-tab menu, modals) are non-optional: the overlay waits for them to render.
 * `optional` steps are dropped at start when the device does not show that
 * control (no notifications yet, monitor metric disabled, preview toolbar item
 * hidden).
 */
export const ONBOARDING_STEPS: OnboardingStep[] = [
  {
    id: 'terminal-menu',
    titleKey: 'onboarding.step.terminal.title',
    bodyKey: 'onboarding.step.terminal.body',
    selector: sel('#tab-content'),
    advance: 'contextmenu',
    placement: 'center',
  },
  {
    id: 'split',
    titleKey: 'onboarding.step.split.title',
    bodyKey: 'onboarding.step.split.body',
    selector: sel('[data-tour="ctx-split-right"]'),
    advance: 'click',
    placement: 'right',
  },
  {
    id: 'terminal-menu-broadcast',
    titleKey: 'onboarding.step.terminalBroadcast.title',
    bodyKey: 'onboarding.step.terminalBroadcast.body',
    selector: sel('#tab-content'),
    advance: 'contextmenu',
    placement: 'center',
  },
  {
    id: 'broadcast',
    titleKey: 'onboarding.step.broadcast.title',
    bodyKey: 'onboarding.step.broadcast.body',
    selector: sel('[data-tour="ctx-broadcast"]'),
    advance: 'click',
    placement: 'right',
  },
  {
    id: 'bookmarks',
    titleKey: 'onboarding.step.bookmarks.title',
    bodyKey: 'onboarding.step.bookmarks.body',
    selector: sel('#tab-content'),
    advance: 'manual',
    placement: 'center',
  },
  {
    id: 'mission-control',
    titleKey: 'onboarding.step.mission.title',
    bodyKey: 'onboarding.step.mission.body',
    selector: sel('[data-tour="mission-control"]'),
    advance: 'click',
    placement: 'bottom',
  },
  {
    id: 'overview-return',
    titleKey: 'onboarding.step.overview.title',
    bodyKey: 'onboarding.step.overview.body',
    selector: sel('[data-tour="overview-close"]'),
    advance: 'click',
    placement: 'left',
  },
  {
    id: 'notifications',
    titleKey: 'onboarding.step.notifications.title',
    bodyKey: 'onboarding.step.notifications.body',
    selector: sel('[data-tour="notifications"]'),
    advance: 'click',
    placement: 'bottom',
    optional: true,
  },
  {
    id: 'file-preview',
    titleKey: 'onboarding.step.files.title',
    bodyKey: 'onboarding.step.files.body',
    selector: sel('[data-tour="file-preview"]'),
    advance: 'click',
    placement: 'bottom',
    optional: true,
  },
  {
    id: 'plugins-menu',
    titleKey: 'onboarding.step.plugins.title',
    bodyKey: 'onboarding.step.plugins.body',
    selector: sel('[data-tour="plugins-menu"]'),
    advance: 'click',
    placement: 'bottom',
  },
  {
    id: 'plugin-market',
    titleKey: 'onboarding.step.pluginMarket.title',
    bodyKey: 'onboarding.step.pluginMarket.body',
    selector: sel('[data-tour="plugin-market"]'),
    advance: 'click',
    placement: 'right',
  },
  {
    id: 'plugin-market-page',
    titleKey: 'onboarding.step.pluginMarketPage.title',
    bodyKey: 'onboarding.step.pluginMarketPage.body',
    selector: sel('[data-tour="plugin-market-list"]'),
    advance: 'manual',
    placement: 'right',
  },
  {
    id: 'new-tab',
    titleKey: 'onboarding.step.newTab.title',
    bodyKey: 'onboarding.step.newTab.body',
    selector: sel('#tab-new-btn'),
    advance: 'click',
    placement: 'bottom',
  },
  {
    id: 'ssh',
    titleKey: 'onboarding.step.ssh.title',
    bodyKey: 'onboarding.step.ssh.body',
    selector: sel('[data-tour="newtab-ssh"]'),
    advance: 'click',
    placement: 'right',
  },
  {
    id: 'ssh-add',
    titleKey: 'onboarding.step.sshAdd.title',
    bodyKey: 'onboarding.step.sshAdd.body',
    selector: sel('[data-tour="ssh-add"]'),
    advance: 'click',
    placement: 'bottom',
  },
  {
    id: 'ssh-cancel',
    titleKey: 'onboarding.step.sshCancel.title',
    bodyKey: 'onboarding.step.sshCancel.body',
    selector: sel('[data-tour="ssh-cancel"]'),
    advance: 'click',
    placement: 'top',
  },
  {
    id: 'ssh-close',
    titleKey: 'onboarding.step.sshClose.title',
    bodyKey: 'onboarding.step.sshClose.body',
    selector: sel('[data-tour="ssh-close"]'),
    advance: 'click',
    placement: 'left',
  },
  {
    id: 'monitor',
    titleKey: 'onboarding.step.monitor.title',
    bodyKey: 'onboarding.step.monitor.body',
    selector: sel('[data-tour="metric-cpu"]'),
    advance: 'click',
    placement: 'top',
    optional: true,
  },
  {
    id: 'settings',
    titleKey: 'onboarding.step.settings.title',
    bodyKey: 'onboarding.step.settings.body',
    selector: sel('[data-tour="settings"]'),
    advance: 'click',
    placement: 'bottom',
  },
  {
    id: 'mobile',
    titleKey: 'onboarding.step.mobile.title',
    bodyKey: 'onboarding.step.mobile.body',
    selector: sel('[data-tour="access-url"]'),
    advance: 'manual',
    placement: 'bottom',
    prepare: () => clickWhenReady('#settings-tab-general'),
  },
  {
    id: 'about',
    titleKey: 'onboarding.step.about.title',
    bodyKey: 'onboarding.step.about.body',
    selector: sel('#settings-tab-about'),
    advance: 'click',
    placement: 'bottom',
  },
  {
    id: 'quick-start',
    titleKey: 'onboarding.step.quickStart.title',
    bodyKey: 'onboarding.step.quickStart.body',
    selector: sel('[data-tour="quick-start"]'),
    advance: 'manual',
    placement: 'bottom',
  },
]
