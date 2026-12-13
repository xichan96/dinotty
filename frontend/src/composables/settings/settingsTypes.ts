import type { KeyBinding } from './useKeybindings'
import type { PreviewOpenMode } from '../../types/floatWindow'
import type { PreviewToolbarItem } from '../../utils/previewToolbar'
import type {
  Settings as WireSettings,
  ThemeConfig as WireThemeConfig,
  TextConfig as WireTextConfig,
  NotificationHook,
} from '../../types/generated'

export type WorkspaceBadgeMode = 'off' | 'tab' | 'icon' | 'both'
/** 'builtin' | 'system' 为宿主键盘；其余字符串为键盘插件 id（keyboard-plugin-design.md §3.2C） */
export type MobileInputMode = 'builtin' | 'system' | (string & {})
export type SystemToolbarMode = 'follow_ime' | 'persistent_mobile'
/**
 * The settings schema version this client advertises when it saves.
 *
 * This is a client-side legacy-preservation contract, not the server's
 * persisted settings version. The server reads it in
 * `preserve_current_settings_on_legacy_put` (`src/settings/handlers.rs`) and
 * keeps fields the saving client did not understand when the value is below
 * 12 / 13 / 14. It is deliberately not `CURRENT_SETTINGS_VERSION` (currently
 * 16): v15 (remote-server roster) and v16 (`preview.allow_external` default
 * flip) need no client field protection, so advertising 16 would make the
 * server treat this client as modern and overwrite fields it may not preserve.
 *
 * Do not bump this number in isolation. Any change must be mirrored in the
 * server's compatibility branches above; do not "helpfully" align it with
 * CURRENT_SETTINGS_VERSION.
 */
export const SETTINGS_SCHEMA_VERSION = 14
export const IME_KEYBOARD_OVERLAP_MIN = 0
export const IME_KEYBOARD_OVERLAP_MAX = 300

/**
 * The settings the UI holds: the generated wire shape, with the few places
 * where the client is deliberately narrower or carries display-only data
 * spelled out. Everything else — bookmarks, monitor, log, auth, themes — comes
 * from `src/settings/types/`, so a server field added there is visible here
 * without a second edit.
 */
export type SettingsData = Omit<
  WireSettings,
  | 'auth'
  | 'keybindings'
  | 'preview'
  | 'preview_open_modes'
  | 'ssh_profiles'
  | 'text'
  | 'notification'
  | 'plugin_prefs'
  | 'action_keyboard'
  | 'action_keyboard_user_default'
  | 'system_keyboard'
  | 'system_keyboard_user_default'
  | 'toolbar_quick_keys'
  | 'theme'
> & {
  theme: Omit<WireThemeConfig, 'custom'> & {
    custom: {
      foreground?: string
      background?: string
      cursor?: string
      ansi?: (string | undefined)[]
    } | null
  }
  auth: Omit<WireSettings['auth'], 'login_method'> & {
    login_method: 'token' | 'verification_code'
  }
  keybindings: Record<string, KeyBinding>
  preview: Omit<WireSettings['preview'], 'toolbar_items'> & {
    toolbar_items: PreviewToolbarItem[]
  }
  preview_open_modes?: Partial<Record<'files' | 'web', PreviewOpenMode>>
  ssh_profiles: SshProfile[]
  text: TextConfig
  notification: NotificationConfig
  plugin_prefs: PluginPrefsConfig
  action_keyboard: ActionKeyboardConfig | null
  action_keyboard_user_default?: ActionKeyboardConfig | null
  system_keyboard: SystemKeyboardConfig | null
  system_keyboard_user_default?: SystemKeyboardConfig | null
  toolbar_quick_keys: ActionKey[]
  /** In-memory only; the server never echoes it. */
  auth_token?: string
}

export type { OpenApiConfig } from '../../types/generated'

export type { McpConfig } from '../../types/generated'

export type { LogConfig } from '../../types/generated'

export interface NotificationConfig {
  enabled: boolean
  bell: { enabled: boolean; debounce_ms: number }
  osc_notify: boolean
  osc_notify_debounce_ms: number
  idle_reminder: boolean
  command_complete: { enabled: boolean; threshold_seconds: number }
  keyword_match: { pattern: string; notification_type: string; case_sensitive: boolean }[]
  channels: {
    sound: boolean
    vibration: boolean

    panel: boolean
    tab_indicator: boolean
  }
  sounds: Record<string, { source: 'builtin' | 'custom'; value: string; volume: number }>
  hooks: NotificationHook[]
}

export type { NotificationHook } from '../../types/generated'

export type { MonitorConfig } from '../../types/generated'

export type TextConfig = Omit<WireTextConfig, 'cursor_style'> & {
  cursor_style: 'block' | 'underline' | 'bar'
}

export interface SshProfile {
  id: string
  name: string
  host: string
  port: number
  username: string
  auth_method: SshAuthMethod
  group?: string | null
  default_command?: string | null
}

export type SshAuthMethod =
  | { type: 'password'; password: string }
  | { type: 'key_file'; key_path: string; passphrase?: string | null }
  | { type: 'key_inline'; private_key: string; passphrase?: string | null }

export type { CommandBookmark } from '../../types/generated'

export type { WorkspaceBookmark } from '../../types/generated'

export type { WebBookmark } from '../../types/generated'

export type { RecentEntry } from '../../types/generated'

export interface PluginPrefsConfig {
  hidden_toolbar: string[]
  /** Overlay ids the user has turned off in the plugin tab (persistent). */
  hidden_overlays: string[]
  show_incompatible: boolean
  /** Per-plugin open mode for component plugins; absent key = 'tab'. */
  open_modes?: Record<string, 'tab' | 'floating' | 'pane'>
  /** Per-plugin floating-window opacity (0.3–1); absent key = fully opaque. */
  float_opacity?: Record<string, number>
}

export interface ActionKey {
  label: string
  kind?: 'send' | 'action'
  action?: string
  display?: 'icon' | 'text'
  send?: string
  style?: string
  shape?: 'arrow' | 'button'
  repeat?: boolean
  special?: string
  auto_enter?: boolean
  grow?: number
  icon?: object
}

export interface ActionBottomCluster {
  rows: ActionKey[][]
  enter: ActionKey
  enter_width?: number
}

export interface ActionKeyboardConfig {
  rows: ActionKey[][]
  bottom?: ActionBottomCluster
}

export interface SystemKeyboardConfig {
  upper: ActionKey[]
  pages: ActionKey[][]
  lower_enabled?: boolean
  upper_pinned?: number
  lower_pinned?: number
}

export const DEFAULT_SYSTEM_KEYBOARD: SystemKeyboardConfig = {
  upper: [
    { label: 'History', kind: 'action', action: 'system.history' },
    { label: 'Bookmarks', kind: 'action', action: 'openBookmarks' },
    { label: 'Extended', kind: 'action', action: 'system.extended' },
    { label: 'Actions', kind: 'action', action: 'system.actions' },
  ],
  pages: [
    [
      { label: 'Esc', kind: 'send', send: '\x1b' },
      { label: 'Tab', kind: 'send', send: '\t' },
      { label: 'Ctrl', kind: 'send', send: '', special: 'ctrl', display: 'text' },
      { label: 'Alt', kind: 'send', send: '', special: 'alt', display: 'text' },
      { label: '/', kind: 'send', send: '/' },
      { label: '|', kind: 'send', send: '|' },
      { label: '~', kind: 'send', send: '~' },
      { label: '-', kind: 'send', send: '-' },
      { label: '^C', kind: 'send', send: '\x03' },
      { label: '^I', kind: 'send', send: '\t' },
      { label: '^S', kind: 'send', send: '\x13' },
      { label: '^Z', kind: 'send', send: '\x1a' },
    ],
  ],
  lower_enabled: true,
  upper_pinned: 0,
  lower_pinned: 0,
}

export const DEFAULT_ACTION_BOTTOM: ActionBottomCluster = {
  rows: [
    [
      { label: 'yes', send: 'yes\r', grow: 1, shape: 'button' },
      { label: 'no', send: 'no\r', grow: 1, shape: 'button' },
      { label: '↑', send: '\x1b[A', repeat: true, grow: 1, shape: 'arrow' },
    ],
    [
      { label: 'continue', send: 'continue\r', grow: 2, shape: 'button' },
      { label: '↓', send: '\x1b[B', repeat: true, grow: 1, shape: 'arrow' },
    ],
  ],
  enter: { label: '↵', kind: 'send', send: '\r' },
  enter_width: 0.28,
}

export const DEFAULT_ACTION_KEYBOARD: ActionKeyboardConfig & {
  rows: (ActionKey & { send: string })[][]
} = {
  rows: [
    [
      { label: '🔖', send: '', special: 'bookmarks' },
      { label: 'claude', send: 'claude', auto_enter: true, display: 'icon' },
      { label: 'codex', send: 'codex', auto_enter: true, display: 'icon' },
      { label: 'opencode', send: 'opencode', auto_enter: true, display: 'icon' },
    ],
    [
      { label: 'esc', send: '\x1b', style: 'danger' },
      { label: 'ctrl+c', send: '\x03', style: 'danger' },
      { label: 'clear', send: 'clear', auto_enter: true },
      { label: '⌫', send: '\x7f', repeat: true, grow: 1.5 },
    ],
    [
      { label: 'PlanMode', send: '\x1b[Z', auto_enter: true, grow: 1.75 },
      { label: 'tab', send: '\t', grow: 1.5 },
      { label: '/', send: '/' },
      { label: '/clear', send: '/clear', auto_enter: true },
      { label: '/model', send: '/model', auto_enter: true },
    ],
  ],
  bottom: DEFAULT_ACTION_BOTTOM,
}
