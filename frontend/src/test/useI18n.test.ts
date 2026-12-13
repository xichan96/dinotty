import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { useI18n, t } from '../composables/settings/useI18n'
import { tables } from '../composables/i18n/tables'
import { settings } from '../composables/settings/useSettings'

// Behavioral tests for the new confirm-before-close-tab i18n strings.
// These keys are added by Task 3 in openspec change `confirm-before-close-tab`.
// Spec: openspec/changes/confirm-before-close-tab/specs/tab-close-confirmation/spec.md

// Required keys: 3 settings.* keys (General tab toggle row) + 4 confirm.* keys (modal)
// Renamed from EN_KEYS to TASK3_KEYS (M1: name was misleading — used in both locales)
const TASK3_KEYS = [
  'settings.confirmBeforeCloseTab',
  'settings.confirmBeforeCloseTabHint',
  'settings.behavior',
  'confirm.closeTabTitle',
  'confirm.closeTabMessage',
  'confirm.closeTabConfirm',
  'confirm.closeTabCancel',
] as const

const QKB1_KEYS = [
  'keybinding.term.newline',
  'keybinding.term.lineStart',
  'keybinding.term.lineEnd',
  'keybinding.term.deleteToLineStart',
  'mobileKb.pasteTerminal',
  'mobileKb.findTerminal',
  'mobileKb.clipboardEmpty',
  'mobileKb.pasteFailed',
  'mobileKb.confirmMultiline',
  'search.placeholder',
  'search.resultCount',
  'search.noResults',
  'search.previous',
  'search.next',
  'search.close',
] as const

describe('useI18n - confirm-before-close-tab strings', () => {
  describe('English locale', () => {
    beforeEach(() => {
      // Force English locale for these tests
      settings.locale = 'en'
    })

    it.each(TASK3_KEYS)('t(%s) returns a non-empty string (key exists in messages.en)', (key) => {
      const { t } = useI18n()
      const value = t(key)
      // If key is missing, t() returns the key itself. We assert it's different
      // from the key AND is a non-empty trimmed string.
      expect(value).not.toBe(key)
      expect(typeof value).toBe('string')
      expect(value.trim().length).toBeGreaterThan(0)
    })
  })

  describe('Chinese locale', () => {
    beforeEach(() => {
      settings.locale = 'zh'
    })

    it.each(TASK3_KEYS)('t(%s) returns a non-empty string (key exists in messages.zh)', (key) => {
      const { t } = useI18n()
      const value = t(key)
      expect(value).not.toBe(key)
      expect(typeof value).toBe('string')
      expect(value.trim().length).toBeGreaterThan(0)
    })
  })

  describe('parity', () => {
    it('en and zh both define the same 7 new keys (no missing translation)', () => {
      // Dynamic import to peek at the messages table via the actual `t` behavior
      // across both locales for the same key set.
      const enResults: Record<string, string> = {}
      const zhResults: Record<string, string> = {}
      // en pass
      settings.locale = 'en'
      const enT = useI18n().t
      for (const k of TASK3_KEYS) enResults[k] = enT(k)
      // zh pass
      settings.locale = 'zh'
      const zhT = useI18n().t
      for (const k of TASK3_KEYS) zhResults[k] = zhT(k)

      for (const k of TASK3_KEYS) {
        // In both locales, t() must NOT fall back to the key itself
        expect(enResults[k], `en missing translation for ${k}`).not.toBe(k)
        expect(zhResults[k], `zh missing translation for ${k}`).not.toBe(k)
      }
    })

    it('en and zh values differ (sanity: not the same hard-coded string)', () => {
      // Each `useI18n()` instance creates a `computed` that snapshots the
      // current `settings.locale` on first access. Set locale first, then
      // grab a fresh `t` for that locale, then switch.
      settings.locale = 'en'
      const enConfirmTitle = useI18n().t('confirm.closeTabTitle')

      settings.locale = 'zh'
      const zhConfirmTitle = useI18n().t('confirm.closeTabTitle')

      // At least the values for the new keys should not be identical
      // between locales — Chinese strings should differ from English.
      expect(enConfirmTitle).not.toBe(zhConfirmTitle)
      expect(enConfirmTitle.trim().length).toBeGreaterThan(0)
      expect(zhConfirmTitle.trim().length).toBeGreaterThan(0)
    })
  })

  // I2: Positive assertions — lock down the exact value of each new key.
  // These catch silent regressions (e.g. typo, accidental edits, value drift)
  // that the non-empty assertion above cannot.
  //
  // `confirm.closeTabMessage` is intentionally a *prefix* sentence: the
  // caller (Task 5 App.vue) appends the tab title before the closing
  // punctuation, e.g. `t('confirm.closeTabMessage') + ' "' + title + '"?'`
  // and the resulting sentence must read naturally in each locale.
  describe('exact values (positive assertions)', () => {
    it.each([
      ['en', 'settings.confirmBeforeCloseTab', 'Confirm before closing terminal tab'],
      [
        'en',
        'settings.confirmBeforeCloseTabHint',
        'Show a confirmation dialog before closing a terminal tab',
      ],
      ['en', 'settings.behavior', 'Behavior'],
      ['en', 'confirm.closeTabTitle', 'Close session?'],
      [
        'en',
        'confirm.closeTabMessage',
        'Closing this session will terminate all running processes. Close',
      ],
      ['en', 'confirm.closeTabConfirm', 'Close'],
      ['en', 'confirm.closeTabCancel', 'Cancel'],
      ['zh', 'settings.confirmBeforeCloseTab', '关闭终端 tab 前显示确认'],
      ['zh', 'settings.confirmBeforeCloseTabHint', '关闭终端 tab 前弹出确认对话框'],
      ['zh', 'settings.behavior', '行为'],
      ['zh', 'confirm.closeTabTitle', '关闭会话？'],
      ['zh', 'confirm.closeTabMessage', '关闭此会话将终止所有正在运行的进程。仍要关闭'],
      ['zh', 'confirm.closeTabConfirm', '关闭'],
      ['zh', 'confirm.closeTabCancel', '取消'],
    ] as const)('t(%j) in %s locale returns the exact expected value', (locale, key, expected) => {
      settings.locale = locale
      const { t } = useI18n()
      expect(t(key)).toBe(expected)
    })
  })
})

describe('useI18n - QKB1 strings', () => {
  it.each(['en', 'zh'] as const)('defines every QKB1 key in %s', (locale) => {
    settings.locale = locale
    const { t } = useI18n()
    for (const key of QKB1_KEYS) expect(t(key), `${locale} missing ${key}`).not.toBe(key)
  })

  it('uses the audited exact mobile shortcut strings', () => {
    settings.locale = 'en'
    expect(useI18n().t('mobileKb.confirmMultiline', { n: 4 })).toBe(
      'Clipboard has 4 lines — tap again to paste'
    )
    settings.locale = 'zh'
    expect(useI18n().t('mobileKb.confirmMultiline', { n: 4 })).toBe('剪贴板含 4 行，再点一次粘贴')
  })
})

describe('useI18n - quick-send and keyboard-guard copy', () => {
  it.each([
    ['en', 'settings.keyboard.quickSendThreshold', 'Single-confirmation character limit'],
    [
      'en',
      'settings.keyboard.quickSendThresholdHint',
      'At or below this character count, one confirmation sends the message; above it, confirm again. Set to 0 to always require two confirmations.',
    ],
    ['en', 'settings.keyboard.guardMode.label', 'Keyboard guard'],
    ['en', 'settings.keyboard.guardMode.off', 'Off'],
    ['en', 'settings.keyboard.guardMode.collapseOnly', 'Manual close'],
    ['en', 'settings.keyboard.guardMode.openOnly', 'Manual open'],
    ['en', 'settings.keyboard.guardMode.both', 'Manual open & close'],
    [
      'en',
      'settings.keyboard.guardMode.hint',
      'Choose whether opening or closing the keyboard must always use the keyboard button to prevent accidental activation.',
    ],
    ['zh', 'settings.keyboard.quickSendThreshold', '消息发送仅需单次确认的字符上限'],
    [
      'zh',
      'settings.keyboard.quickSendThresholdHint',
      '不超过该字符数时，确认一次即可发送；超过后需再次确认。0 表示始终需要二次确认。',
    ],
    ['zh', 'settings.keyboard.guardMode.label', '键盘防护'],
    ['zh', 'settings.keyboard.guardMode.off', '关闭'],
    ['zh', 'settings.keyboard.guardMode.collapseOnly', '手动关闭'],
    ['zh', 'settings.keyboard.guardMode.openOnly', '手动开启'],
    ['zh', 'settings.keyboard.guardMode.both', '手动开关'],
    [
      'zh',
      'settings.keyboard.guardMode.hint',
      '控制键盘是否一定需通过键盘按钮手动开启或关闭，从而防止误触。',
    ],
  ] as const)('keeps the audited %s value for %s', (locale, key, expected) => {
    settings.locale = locale
    expect(useI18n().t(key)).toBe(expected)
  })
})

describe('follow-system locale (auto)', () => {
  let languageSpy: ReturnType<typeof vi.spyOn> | undefined

  function mockNavigatorLanguage(lang: string) {
    languageSpy?.mockRestore()
    languageSpy = vi.spyOn(navigator, 'language', 'get').mockReturnValue(lang)
  }

  afterEach(() => {
    languageSpy?.mockRestore()
    languageSpy = undefined
  })

  // `auto` keeps the browser's full tag instead of collapsing it to a builtin:
  // the tag is what plugins observe through `getLocale()`, and a plugin may ship
  // strings for a language the app's own UI packs do not cover. Picking a
  // *table* is the separate job of `tables.tableFor`, which matches on the
  // primary subtag (`zh-CN` -> `zh`).
  it("resolves 'auto' to the browser tag when the browser language is Chinese", () => {
    mockNavigatorLanguage('zh-CN')
    settings.locale = 'auto'
    expect(useI18n().locale.value).toBe('zh-CN')
  })

  it("resolves 'auto' to the browser tag when the browser language is not Chinese", () => {
    mockNavigatorLanguage('en-US')
    settings.locale = 'auto'
    expect(useI18n().locale.value).toBe('en-US')
  })

  it('uses the resolved language for t()', () => {
    mockNavigatorLanguage('fr-FR')
    settings.locale = 'auto'
    expect(useI18n().t('settings.language')).toBe('Language')
  })
})

// Replaces `formatCloseTabMessage`, which branched on the locale (`en` vs
// everything else) and so handed every non-English language CJK brackets —
// German got 「Titel」？. The quoting now lives in the table, so each language
// supplies its own and there is no locale comparison left to widen.
describe('close-tab message with title', () => {
  it.each([
    ['en', "Closing this session will terminate all running processes. Close 'npm install'?"],
    ['zh', '关闭此会话将终止所有正在运行的进程。仍要关闭「npm install」？'],
  ] as const)('renders the %s variant from the table', (locale, expected) => {
    settings.locale = locale
    expect(useI18n().t('confirm.closeTabMessageWithTitle', { title: 'npm install' })).toBe(expected)
  })

  it('leaves an apostrophe in the title unescaped, matching the previous behaviour', () => {
    settings.locale = 'en'
    expect(useI18n().t('confirm.closeTabMessageWithTitle', { title: "it's running" })).toBe(
      "Closing this session will terminate all running processes. Close 'it's running'?"
    )
  })
})

describe('placeholder substitution', () => {
  // `t()` used `String.replace`, which replaces only the first occurrence, so a
  // message naming the same placeholder twice kept a literal `{x}`. No builtin
  // message does that today, but a language pack easily could — German and
  // Russian inflection repeat a noun — which is what makes it reachable.
  it('replaces every occurrence of a repeated placeholder', () => {
    settings.locale = 'en'
    // A variable, not a literal: `i18nCoverage.test.ts` scans for `t('...')`
    // literals and asserts each is a real key in both tables. This key is
    // deliberately not — it exists only for the duration of this test — and the
    // dynamic-key case is the one that scanner documents as out of scope.
    const key = 'test.repeatedPlaceholder'
    tables.en![key] = 'a {x} b {x} c {y}'
    try {
      expect(t(key, { x: 'Z', y: 'W' })).toBe('a Z b Z c W')
    } finally {
      delete tables.en![key]
    }
  })
})
