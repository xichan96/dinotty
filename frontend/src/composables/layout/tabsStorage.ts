// Persisted tab state, with a one-time schema migration.
//
// Layouts from the server are normalized where they are parsed (Rust
// `PaneLayout::from_raw`: legacy directions become horizontal/vertical, split
// ids are filled in). localStorage is the other authoritative input: it can
// still hold layouts written by older builds, so it is normalized once, when
// the stored schema version is older, and written back in the current form.
// After that read paths use the stored tree as-is — there is no per-read
// normalization fallback.
import { genSplitId } from '../../types/pane'
import { scopedKey } from '../remote/serverScope'
import { isLocalActive } from '../remote/activeServer'

/** Bump when a future build changes the persisted tab/layout shape. */
export const TABS_STORAGE_VERSION = 2

const STORAGE_BASE = 'dinotty_tabs'
/** Pre-namespacing key, still read once on the local server. */
const LEGACY_GLOBAL_KEY = 'dinotty_tabs'

interface StoredPayload {
  version?: number
  tabs?: unknown[]
  activeIdx?: number
}

function parsePayload(raw: string | null): StoredPayload | null {
  if (!raw) return null
  try {
    const parsed = JSON.parse(raw)
    return parsed && typeof parsed === 'object' ? (parsed as StoredPayload) : null
  } catch {
    return null
  }
}

/** Map any historical position/axis value onto the axis the renderer uses. */
function normalizePersistedDirection(direction: unknown): 'horizontal' | 'vertical' {
  return direction === 'vertical' || direction === 'top' || direction === 'bottom'
    ? 'vertical'
    : 'horizontal'
}

/** Normalize a legacy layout tree in place: axis directions and split ids. */
export function normalizePersistedLayout(node: unknown): unknown {
  if (!node || typeof node !== 'object') return node
  const record = node as Record<string, unknown>
  if (record.type === 'split') {
    record.direction = normalizePersistedDirection(record.direction)
    if (typeof record.id !== 'string' || record.id === '') record.id = genSplitId()
    if (Array.isArray(record.children)) {
      record.children = record.children.map(normalizePersistedLayout)
    }
  }
  return node
}

/** Normalize the layout of one saved tab, if it has one. */
export function normalizePersistedTab(tab: unknown): unknown {
  if (tab && typeof tab === 'object') {
    const record = tab as Record<string, unknown>
    if ('layout' in record) record.layout = normalizePersistedLayout(record.layout)
  }
  return tab
}

/**
 * Read the saved tabs for the active server, migrating an older payload once.
 *
 * Order: the server-scoped key first; on the local server the pre-namespacing
 * key is the fallback. A payload without the current version is normalized
 * and written back under the scoped key, then the legacy global key (if that
 * was the source) is removed so the migration cannot run twice.
 */
export function loadPersistedTabs(): unknown[] {
  if (typeof localStorage === 'undefined') return []

  const scoped = scopedKey(STORAGE_BASE)
  let sourceKey = scoped
  let payload = parsePayload(localStorage.getItem(scoped))
  if (!payload && isLocalActive()) {
    payload = parsePayload(localStorage.getItem(LEGACY_GLOBAL_KEY))
    if (payload) sourceKey = LEGACY_GLOBAL_KEY
  }
  if (!payload) return []

  const tabs = Array.isArray(payload.tabs) ? payload.tabs : []
  if (payload.version === TABS_STORAGE_VERSION) return tabs

  const migrated = tabs.map(normalizePersistedTab)
  localStorage.setItem(
    scoped,
    JSON.stringify({
      version: TABS_STORAGE_VERSION,
      tabs: migrated,
      activeIdx: typeof payload.activeIdx === 'number' ? payload.activeIdx : -1,
    })
  )
  if (sourceKey === LEGACY_GLOBAL_KEY) localStorage.removeItem(LEGACY_GLOBAL_KEY)
  return migrated
}

/** Persist tabs in the current schema version. */
export function savePersistedTabs(tabs: unknown[], activeIdx: number): void {
  if (typeof localStorage === 'undefined') return
  localStorage.setItem(
    scopedKey(STORAGE_BASE),
    JSON.stringify({ version: TABS_STORAGE_VERSION, tabs, activeIdx })
  )
}
