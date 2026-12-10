import * as vue from 'vue'
import { createApp, type App, type Component } from 'vue'
import { createPinia } from 'pinia'
import Toast, { POSITION, type PluginOptions } from 'vue-toastification'
import 'vue-toastification/dist/index.css'
import '@xterm/xterm/css/xterm.css'
import './styles/base.css'
import './styles/layout.css'
import './styles/mission-control.css'
import './styles/mobile-keyboard.css'
import { installHostBridge } from './keyboard/installHostBridge'
import { loadLocale, normalizeLocale } from './composables/settings/useI18n'
import { settings } from './composables/settings/useSettings'
import { installErrorReporting, reportVueError } from './utils/errorReport'

/**
 * Shared bootstrap for every HTML entry (main window and detached terminal
 * window).
 *
 * Each entry must install the same runtime before its root component mounts:
 * the active locale table (`t()` is synchronous and falls back to raw keys
 * until the lazy chunk lands), the host bridge for externally-built plugin
 * bundles, the reporting of unhandled errors, Pinia, and Toast. Keeping the
 * sequence here means a future entry cannot silently skip one and still
 * render `app.*` as untranslated keys, or lose its errors again.
 */

const toastOptions: PluginOptions = {
  position: POSITION.TOP_RIGHT,
  timeout: 5000,
  closeOnClick: false,
  pauseOnFocusLoss: true,
  pauseOnHover: true,
  draggable: true,
  showCloseButtonOnHover: true,
  closeButton: 'button',
  icon: true,
}

/**
 * Load the active locale and install the plugin host bridge.
 *
 * Must complete before the root component renders: the tables are lazy chunks,
 * and the bridge hands `t()` (and the other shared singletons) to plugin
 * bundles that load after startup.
 */
export async function prepareRuntime(): Promise<void> {
  // Shared Vue runtime for externally-built plugin bundles
  // (keyboard-plugin-design.md §5 Phase 1b). Set here, not in an entry file, so
  // the detached window can load plugin panes with the same bridge the main
  // window uses. Must be assigned before any bridged plugin is imported.
  ;(window as unknown as Record<string, unknown>).__DINOTTY_VUE__ = vue
  await loadLocale(normalizeLocale(settings.locale))
  installHostBridge()
  // From here on, an error that escapes to the window is reported, not lost.
  installErrorReporting()
}

/** Create the root app with the shared plugins and mount it into `selector`. */
export function mountApp(root: Component, selector = '#app'): App {
  const app = createApp(root)
  app.use(createPinia())
  app.use(Toast, toastOptions)
  // An error that escapes a component goes where one that escapes to the
  // window goes.
  app.config.errorHandler = reportVueError
  app.mount(selector)
  return app
}
