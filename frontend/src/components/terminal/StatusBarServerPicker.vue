<template>
  <div class="status-bar-server-wrap">
    <button
      class="status-bar-server"
      :class="{ 'is-open': serverPickerOpen }"
      :title="chipTitle"
      aria-haspopup="true"
      :aria-expanded="serverPickerOpen"
      @click.stop="toggleServerPicker()"
    >
      <!-- Icon size, gap and padding are `.status-bar-item`'s, so the chip
         reads as one more metric rather than as a separate control. -->
      <Server class="server-icon" :size="14" />
      <span class="server-name" :class="{ stale: currentMissing }">{{ activeServerLabel }}</span>
      <span class="server-dot" :class="{ 'is-offline': chipOffline }" />
    </button>
    <!-- On a phone the 24px status bar leaves no room for a usable popover,
       so the same list becomes a bottom sheet. The backdrop is fixed, which
       is also why `.is-elevated` lifts the whole bar above Mission
       Control's backdrop (see the CSS below). -->
    <div
      v-if="serverPickerOpen && isMobile"
      class="server-sheet-backdrop"
      @click="closeServerPicker"
    />
    <div
      v-if="serverPickerOpen"
      class="server-picker"
      :class="{ 'server-picker--sheet': isMobile }"
      :role="isMobile ? 'dialog' : undefined"
      :aria-modal="isMobile ? 'true' : undefined"
      :aria-label="isMobile ? t('server.switch') : undefined"
      @click.stop
    >
      <template v-if="isMobile">
        <div class="server-sheet-grab" aria-hidden="true" />
        <div class="server-sheet-head">
          <span class="server-sheet-title">{{ t('server.switch') }}</span>
          <button
            class="server-sheet-close"
            type="button"
            :aria-label="t('dialog.close')"
            @click.stop="closeServerPicker"
          >
            <X :size="18" />
          </button>
        </div>
      </template>

      <div class="server-picker-scroll">
        <!-- One wrapper per row: the failure notice belongs to the row but
           cannot live inside its <button>, which may hold no interactive
           content of its own - the retry button would be nested. -->
        <div v-for="(s, i) in servers" :key="s.id" class="server-option-row">
          <button
            class="server-option"
            :class="{ 'is-active': s.id === currentId, active: i === cursor }"
            :aria-busy="isBusy(s.id) ? 'true' : undefined"
            @mouseenter="cursor = i"
            @click="onPickServer(s)"
          >
            <span class="server-option-dot" :class="dotClass(s)" />
            <span class="server-option-main">
              <span class="server-option-name">{{ label(s) }}</span>
              <!-- The origin: two LAN boards are easy to name alike, and this
                 is what tells them apart. -->
              <span class="server-option-url">{{ subtitle(s) }}</span>
            </span>
            <!-- A dot alone cannot say "no token", which is the one state that
               means anyone reaching this server is an admin. -->
            <span v-if="statusText(s)" class="server-option-tag" :class="statusKind(s)">
              {{ statusText(s) }}
            </span>
            <span v-if="isBusy(s.id)" class="server-option-spin" />
            <KeyRound
              v-else-if="s.hasToken && !s.local"
              class="server-option-lock"
              :title="t('server.tokenConfigured')"
            />
            <Check
              v-if="s.id === currentId && !isBusy(s.id)"
              class="server-option-check"
              :size="14"
            />
          </button>
          <p v-if="failures[s.id]" class="server-option-error">
            <AlertCircle class="server-option-err-icon" :size="12" />
            <span>{{ failureText(failures[s.id]) }}</span>
            <button class="server-option-retry" @click.stop="onPickServer(s)">
              {{ t('server.retry') }}
            </button>
          </p>
        </div>

        <p v-if="status === 'loading'" class="server-picker-hint">{{ t('server.loading') }}</p>
        <p v-else-if="status === 'unavailable'" class="server-picker-hint">
          {{ t('server.listUnavailable') }}
          <button class="server-option-retry" @click.stop="refreshRemoteServers()">
            {{ t('server.retry') }}
          </button>
        </p>
      </div>

      <button class="server-picker-manage" @click.stop="onManageServers">
        {{ t('server.manage') }}
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, onMounted, onBeforeUnmount, watch } from 'vue'
import { AlertCircle, Check, KeyRound, Server, X } from 'lucide-vue-next'
import { useIsMobile } from '../../composables/ui/useIsMobile'
import { useI18n } from '../../composables/settings/useI18n'
import { switchServer, type SwitchFailure } from '../../composables/remote/activeServer'
import {
  omitKey,
  openServerManager,
  switchFailureText,
} from '../../composables/remote/useRemoteServerAdmin'
import {
  activeServerIdRef,
  closeServerPicker,
  serverPickerOpen,
  toggleServerPicker,
} from '../../composables/app/useAppCore'
import {
  refreshRemoteServers,
  serverVisualState,
  useRemoteServers,
  type ServerEntry,
} from '../../composables/remote/useRemoteServers'
import { useUiStore } from '../../stores/uiStore'

const { t } = useI18n()
const { isMobile } = useIsMobile()
const ui = useUiStore()

// ── Active server chip: the one switch entry ────────────────────────
//
// VS Code's remote indicator, in the same spot: a fixed-width slot at the far
// left of the status bar, always present, saying which server this device is
// on. Clicking it opens the roster.
//
// It is the *only* entry because Mission Control cannot host one. MC's open bit
// is server state (`overviewOpen` mirrors an McOp), so when the active server is
// unreachable MC cannot even open - exactly when a switch is needed most. The
// status bar, by contrast, is local chrome the whole way down.

const syncConnected = computed(() => ui.syncConnected)

// The roster is the hub's `GET /api/remote-servers`, read through
// `useRemoteServers`. Reading it out of the active server's settings payload
// instead would show a different list as soon as a remote server is active,
// because `settings` is relayed.
const { servers, status } = useRemoteServers()

/** "Which server are we on", as *this* component sees it.
 *
 *  Deliberately not `useRemoteServers`'s own `currentId`: that is a `computed`
 *  over `activeServerId()`, which caches a plain module variable and so has no
 *  reactive dependency at all. It never invalidates in a component that stays
 *  mounted - and this bar never unmounts. Mission Control's switcher got away
 *  with it only because MC re-mounts it on every open. `activeServerIdRef` is
 *  the reactive mirror the switch hooks update. */
const currentId = computed(() => activeServerIdRef.value)
/** True when the active id is no longer in the roster (e.g. removed). */
const currentMissing = computed(() => !servers.value.some((s) => s.id === currentId.value))

/** The row the keyboard cursor is on. Re-seeded on the active entry each time
 *  the picker opens (see the `serverPickerOpen` watcher). */
const cursor = ref(0)

function label(s: ServerEntry): string {
  if (s.local) return t('server.local')
  return s.name || s.url || s.id
}

/** The origin, which is what distinguishes two similarly named boards. */
function subtitle(s: ServerEntry): string {
  return s.local ? location.host : s.url
}

function dotClass(s: ServerEntry): string {
  switch (serverVisualState(s, currentId.value)) {
    case 'local':
    case 'current':
      return 'on'
    case 'noToken':
      return 'warn'
    default:
      return 'idle'
  }
}

/** The state as words. Colour is a hint; this is what carries it. */
function statusText(s: ServerEntry): string {
  switch (serverVisualState(s, currentId.value)) {
    case 'current':
      return t('server.statusCurrent')
    case 'noToken':
      return t('server.statusNoToken')
    default:
      return ''
  }
}

function statusKind(s: ServerEntry): string {
  return serverVisualState(s, currentId.value) === 'noToken' ? 'warn' : 'current'
}

const activeServerLabel = computed(() => {
  const s = servers.value.find((x) => x.id === currentId.value)
  return s ? label(s) : t('server.unknown')
})

/** Red for both "the socket is down" and "this id left the roster" - two
 *  different causes of the same "you are not really on that server". */
const chipOffline = computed(() => !syncConnected.value || currentMissing.value)

const chipTitle = computed(() => `${t('server.switch')} - ${activeServerLabel.value}`)

/** The row currently being switched to, if any. One at a time: the teardown
 *  sequence is global, so a second concurrent switch would race the first. */
const switchingId = ref<string | null>(null)
/** Per-row busy keys, so a spinner lands on the row that was clicked. */
const busyIds = ref<Set<string>>(new Set())
/** Last switch failure, per row, so the reason survives until it is retried. */
const failures = ref<Record<string, { failure: SwitchFailure; url: string }>>({})

function isBusy(id: string): boolean {
  return busyIds.value.has(id)
}

function setBusy(id: string, busy: boolean) {
  // Replace rather than mutate: a `ref` holding a Set does not track `add` or
  // `delete` on the Set itself.
  const next = new Set(busyIds.value)
  if (busy) next.add(id)
  else next.delete(id)
  busyIds.value = next
}

function failureText(record: { failure: SwitchFailure; url: string }): string {
  return switchFailureText(t, record.failure, record.url)
}

async function onPickServer(s: ServerEntry) {
  if (s.id === currentId.value) {
    closeServerPicker()
    return
  }
  if (switchingId.value) return

  // A retry supersedes the previous reason for the same row.
  failures.value = omitKey(failures.value, s.id)
  switchingId.value = s.id
  setBusy(s.id, true)
  try {
    const result = await switchServer(s.id)
    if (!result.ok) {
      // switchServer aborts before touching any state, so the old server is
      // still fully usable - keep the picker open and say what went wrong.
      failures.value = {
        ...failures.value,
        [s.id]: { failure: result.failure, url: subtitle(s) },
      }
      return
    }
    closeServerPicker()
  } finally {
    setBusy(s.id, false)
    switchingId.value = null
  }
}

function onManageServers() {
  closeServerPicker()
  openServerManager()
}

function onServerPickerKeydown(e: KeyboardEvent) {
  // Deliberately does not stop propagation: this listener is on `window` in the
  // bubble phase, so swallowing the key here would silence every Escape handler
  // in the app for as long as the picker is open.
  if (!serverPickerOpen.value) return
  switch (e.key) {
    case 'Escape':
      closeServerPicker()
      return
    case 'ArrowDown':
      e.preventDefault()
      cursor.value = (cursor.value + 1) % servers.value.length
      return
    case 'ArrowUp':
      e.preventDefault()
      cursor.value = (cursor.value - 1 + servers.value.length) % servers.value.length
      return
    case 'Enter':
      // A row that already has focus activates natively; this branch is for the
      // path where it does not - the picker was opened by `s` while the focus
      // was still on Mission Control's backdrop.
      if ((e.target as HTMLElement | null)?.closest?.('.server-picker')) return
      e.preventDefault()
      {
        const s = servers.value[cursor.value]
        if (s) void onPickServer(s)
      }
      return
  }
}

onMounted(() => {
  // The picker is opened from elsewhere too (the "Switch Server…" action), so
  // its dismissal has to work whether or not it was opened from the chip. The
  // `click` handler runs after `@click.stop` on the chip and popover, which is
  // what keeps a click inside them from closing it.
  window.addEventListener('keydown', onServerPickerKeydown)
  window.addEventListener('click', closeServerPicker)
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onServerPickerKeydown)
  window.removeEventListener('click', closeServerPicker)
})

// The picker is opened from four places (the chip, the palette, the keybinding,
// and Mission Control's disconnected panel), so the roster is refreshed - and
// the keyboard cursor seeded - on the shared open bit rather than in any one
// caller's click handler.
watch(serverPickerOpen, (open) => {
  if (!open) return
  // Re-seed on the active entry so Up/Down starts from where the user is, not
  // from wherever the mouse last hovered.
  cursor.value = Math.max(
    0,
    servers.value.findIndex((s) => s.id === currentId.value)
  )
  void refreshRemoteServers()
})
</script>

<style scoped>
.status-bar-server-wrap {
  position: relative;
  flex-shrink: 0;
  /* Claim the bar's full height rather than wrapping a pill: on a phone there
     is no keyboard, so this chip is the *only* way to switch servers, and the
     24px the bar has beats the 18px a centred pill would get. */
  align-self: stretch;
  display: flex;
}
/* `.status-bar-item`'s box exactly - gap, padding, font size, line height,
   radius. The chip sits beside three of those, and matching them is what makes
   it read as one more metric instead of as a separate control. */
.status-bar-server {
  display: flex;
  align-items: center;
  gap: 4px;
  background: none;
  border: none;
  color: var(--fg-muted);
  cursor: pointer;
  padding: 2px 4px;
  border-radius: 3px;
  font-family: inherit;
  font-size: 12px;
  line-height: 1;
  /* Capped rather than fixed: the local entry ("LOC", in both locales) is what
     most sessions show, and a fixed 140px left a wide empty gap on every one of
     them. Past the cap a long remote name ellipsises, so the monitor items
     still stop moving; only a short name shifts them. */
  max-width: 140px;
}
.status-bar-server:hover,
.status-bar-server.is-open {
  color: var(--fg-bright);
}
.server-icon {
  flex: none;
}
.server-name {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
/* The active id is no longer in the roster, so the name reads as "unknown".
   Same italic-and-muted treatment the Mission Control switcher used, so the
   state looks the same wherever it is met. */
.server-name.stale {
  color: var(--text-muted, #888);
  font-style: italic;
}
.server-dot {
  flex: none;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--success);
}
.server-dot.is-offline {
  background: var(--danger);
}
/* Opens upward: the bar is pinned to the bottom of the workbench. */
.server-picker {
  position: absolute;
  bottom: calc(100% + 4px);
  left: 0;
  z-index: 10;
  display: flex;
  flex-direction: column;
  min-width: 180px;
  max-width: 320px;
  max-height: min(70vh, 460px);
  padding: 4px;
  background: var(--bg-elevated);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  box-shadow: var(--dialog-shadow);
}

.server-picker-scroll {
  display: flex;
  flex: 1;
  min-height: 0;
  flex-direction: column;
  overflow-y: auto;
  overscroll-behavior: contain;
}

/* ── Mobile: the same list as a bottom sheet ─────────────────── */
/* The bar is only 24px tall, so a popover anchored to it cannot give rows a
   touch-sized target. On a phone the list takes over the bottom of the screen
   instead; the chip itself keeps a 44px hit area. */

.status-bar.is-mobile .status-bar-server {
  position: relative;
}
.status-bar.is-mobile .status-bar-server::before {
  content: '';
  position: absolute;
  top: 50%;
  right: -6px;
  left: -6px;
  height: 44px;
  transform: translateY(-50%);
}

.server-sheet-backdrop {
  position: fixed;
  inset: 0;
  z-index: 10;
  background: rgba(0, 0, 0, 0.55);
}

.server-picker--sheet {
  position: fixed;
  right: 0;
  bottom: 0;
  left: 0;
  z-index: 11;
  width: 100%;
  max-width: none;
  max-height: min(72vh, 640px);
  padding: 0 0 calc(8px + env(safe-area-inset-bottom, 0px));
  border: none;
  border-top: 1px solid var(--border);
  border-radius: 18px 18px 0 0;
  box-shadow: 0 -18px 48px rgba(0, 0, 0, 0.5);
  animation: server-sheet-in 0.2s cubic-bezier(0.2, 0.9, 0.3, 1);
}
@keyframes server-sheet-in {
  from {
    transform: translateY(24px);
    opacity: 0.4;
  }
}

.server-sheet-grab {
  flex: 0 0 auto;
  width: 38px;
  height: 5px;
  margin: 8px auto 0;
  border-radius: 3px;
  background: #565656;
}

.server-sheet-head {
  display: flex;
  flex: 0 0 auto;
  align-items: center;
  min-height: 50px;
  padding: 2px 8px 2px 18px;
}

.server-sheet-title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: var(--fg-bright);
  font-size: 15px;
  font-weight: 650;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.server-sheet-close {
  display: flex;
  flex: 0 0 auto;
  align-items: center;
  justify-content: center;
  width: 44px;
  height: 44px;
  border: none;
  border-radius: 10px;
  background: transparent;
  color: var(--fg-muted);
  cursor: pointer;
  -webkit-tap-highlight-color: transparent;
}
.server-sheet-close:hover,
.server-sheet-close:active {
  background: var(--bg-hover);
  color: var(--fg);
}

.server-picker--sheet .server-picker-scroll {
  padding: 2px 8px 0;
}

.server-picker--sheet .server-option {
  gap: 10px;
  min-height: 58px;
  padding: 9px 12px;
  border-radius: 10px;
}
.server-picker--sheet .server-option-name {
  font-size: 14px;
}
.server-picker--sheet .server-option-url {
  font-size: 11px;
}
.server-picker--sheet .server-option-tag {
  padding: 1px 7px;
  font-size: 10px;
}
.server-picker--sheet .server-option-error {
  padding: 0 12px 7px;
  font-size: 11px;
}
.server-picker--sheet .server-picker-hint {
  padding: 12px;
  font-size: 12px;
}
.server-picker--sheet .server-picker-manage {
  margin: 8px 12px 2px;
  padding: 13px 12px;
  border: 1px solid var(--border);
  border-radius: 11px;
  font-size: 14px;
  text-align: center;
}
.server-picker--sheet .server-picker-manage:active {
  border-color: var(--border-hover);
  background: var(--bg-hover);
  color: var(--fg-bright);
}
.server-option-row {
  display: flex;
  flex-direction: column;
}
.server-option {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 5px 8px;
  font: inherit;
  text-align: left;
  color: var(--text-color);
  background: transparent;
  border: none;
  border-radius: var(--radius);
  cursor: pointer;
}
.server-option:hover {
  background: var(--bg-hover);
}
.server-option.is-active {
  color: var(--accent);
}
/* The keyboard cursor. Hover sets it too, so the two can never disagree about
   which row Enter would pick. */
.server-option.active {
  background: var(--bg-hover);
}
/* Same set of states, and the same colours, as the Mission Control switcher's
   dot: a state has to read the same wherever it is met. */
.server-option-dot {
  flex: none;
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--text-muted, #888);
}
.server-option-dot.on {
  background: var(--accent);
}
.server-option-dot.idle {
  background: var(--text-muted, #888);
}
/* Reachable but with no token configured: anyone who can reach it is an
   admin, so "reachable" must not read as "set up correctly". */
.server-option-dot.warn {
  background: #d97706;
}
.server-option-dot.off {
  background: #dc2626;
}
.server-option-lock {
  flex: none;
  display: flex;
  color: var(--text-muted, #888);
}
.server-option-check {
  flex: none;
  color: var(--accent);
}
.server-option-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
/* The state in words: a coloured dot is not readable on its own, and "no
   token" is the one that means anyone reaching this server is an admin. */
.server-option-tag {
  flex: none;
  padding: 0 5px;
  border: 1px solid var(--border);
  border-radius: 999px;
  font-size: 9px;
  line-height: 1.6;
  color: var(--fg-muted);
}
.server-option-tag.warn {
  border-color: #d97706;
  color: #d97706;
}
/* The probe is two 4s-budgeted requests, so a switch can look inert for a
   while - long enough to be clicked again. */
.server-option-spin {
  flex: none;
  width: 10px;
  height: 10px;
  border: 2px solid var(--fg-muted);
  border-top-color: transparent;
  border-radius: 50%;
  animation: server-option-spin 0.6s linear infinite;
}
@keyframes server-option-spin {
  to {
    transform: rotate(360deg);
  }
}
.server-option-error {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  padding: 0 8px 5px 8px;
  font-size: 10px;
  line-height: 1.4;
  color: var(--danger);
}
.server-option-retry {
  flex: none;
  margin-left: auto;
  padding: 1px 6px;
  border: 1px solid var(--border);
  border-radius: 4px;
  background: none;
  color: var(--text-color);
  font: inherit;
  font-size: 10px;
  cursor: pointer;
}
.server-option-retry:hover {
  background: var(--bg-hover);
  color: var(--accent);
}
.server-option-err-icon {
  flex: none;
}
.server-picker-hint {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  padding: 8px 8px;
  font-size: 11px;
  line-height: 1.4;
  color: var(--fg-muted);
}
.server-picker-manage {
  margin-top: 4px;
  padding: 6px 8px;
  border: none;
  border-top: 1px solid var(--border);
  border-radius: 0;
  background: transparent;
  color: var(--fg-muted);
  font: inherit;
  font-size: 11px;
  text-align: left;
  cursor: pointer;
}
.server-picker-manage:hover {
  color: var(--accent);
}
.server-option-name {
  font-size: 12px;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.server-option-url {
  font-size: 10px;
  color: var(--fg-muted);
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
</style>
