import { randomId } from '../utils/id'
import { initializePaneMru } from './paneMru'

import type { LeafPane as WireLeafPane, SplitPane as WireSplitPane } from './generated'

/** Pane kind. Missing/`terminal` -> PTY-backed; others have no PTY. */
export type PaneKind = 'terminal' | 'plugin' | 'files' | 'web'

/**
 * The leaf as the UI works with it: the generated wire shape with the kind
 * narrowed to the four values the renderer knows. Everything else — title,
 * ratio, zoomed, the kind-specific fields, sourcePaneId — comes from Rust.
 */
export type LeafPane = Omit<WireLeafPane, 'kind'> & {
  type: 'leaf'
  /** Defaults to `terminal` when absent (legacy layouts). */
  kind?: PaneKind | string
}

/**
 * The split as the UI works with it: the renderer needs a stable `id` for the
 * Vue key, so it is required here even though the wire type allows legacy
 * splits without one (`ensureSplitId` supplies it on read).
 */
export type SplitPane = Omit<WireSplitPane, 'id' | 'children'> & {
  type: 'split'
  /** Stable identifier for Vue key (survives reorder). */
  id: string
  /** The client tree, not the wire's raw children. */
  children: PaneLayout[]
}

export type PaneLayout = LeafPane | SplitPane

/** Returns the pane kind, defaulting to `'terminal'` when absent. */
export function paneKind(leaf: LeafPane): PaneKind {
  const kind = leaf.kind
  return kind === 'plugin' || kind === 'files' || kind === 'web' ? kind : 'terminal'
}

/** Drop position for iTerm2-style 4-zone drag-and-drop + editor center drop */
export type DropPosition = 'left' | 'right' | 'top' | 'bottom' | 'center'

/** Terminal tab with split pane layout */
export interface TerminalTab {
  type: 'terminal'
  paneId: string // Tab's stable identifier (not a leaf paneId)
  layout: PaneLayout
  activePaneId: string // Currently focused leaf pane
  paneMru: string[] // Runtime-only; most recently focused pane first
  broadcastMode: boolean
  broadcastActivity: number // Incremented on each broadcast input to re-trigger banner
  customTitle?: string // User-set tab title (overrides shell title)
  cwd?: string // Current working directory (from backend)
  connectionId?: string // SSH profile ID when this tab is an SSH session from a profile
  workspaceId?: string // Explicit workspace assignment (set when SSH tab is created in a workspace)
}

/** Legacy preview side-panel state. Removed from TerminalTab after the
 *  PreviewPanel retirement (preview is now a layout leaf). These fields
 *  still appear in old localStorage, so migratePreviewToLeaf reads them
 *  to convert legacy tabs into layout leaves on load. */
export interface LegacyPreviewState {
  previewVisible?: boolean
  previewAddress?: string
  previewUrl?: string
  previewKind?: 'web' | 'files'
}

type TabWithLegacyPreview = TerminalTab & LegacyPreviewState

/** Plugin tab */
export interface PluginTab {
  type: 'plugin'
  paneId: string
  title: string
  pluginId: string
  workspaceId?: string
}

export type Tab = TerminalTab | PluginTab

/** Migrate old tab format (with direct paneId) to new layout format */
export function migrateTab(raw: any): TerminalTab {
  // Legacy plugin tab -> TerminalTab with single plugin leaf.
  if (raw.type === 'plugin') {
    const paneId = raw.paneId
    return {
      type: 'terminal',
      paneId,
      layout: ensureSplitRoot({
        type: 'leaf',
        kind: 'plugin',
        paneId,
        title: raw.title ?? 'Plugin',
        ratio: 1,
        zoomed: false,
        pluginId: raw.pluginId,
      }),
      activePaneId: paneId,
      paneMru: [paneId],
      broadcastMode: false,
      broadcastActivity: 0,
      workspaceId: raw.workspaceId,
    }
  }
  if (raw.paneId && !raw.layout) {
    const tab: TabWithLegacyPreview = {
      type: 'terminal',
      paneId: raw.paneId,
      layout: ensureSplitRoot({
        type: 'leaf',
        kind: 'terminal',
        paneId: raw.paneId,
        title: raw.title ?? 'Terminal',
        ratio: 1,
        zoomed: false,
      }),
      activePaneId: raw.paneId,
      paneMru: [raw.paneId],
      broadcastMode: false,
      broadcastActivity: 0,
      connectionId: raw.connectionId,
      cwd: raw.cwd,
      workspaceId: raw.workspaceId,
      previewVisible: raw.previewVisible,
      previewAddress: raw.previewAddress,
      previewUrl: raw.previewUrl,
      previewKind: raw.previewKind,
    }
    return migratePreviewToLeaf(tab)
  }
  const tab = raw as TabWithLegacyPreview
  const paneIds = getAllLeaves(tab.layout).map((leaf) => leaf.paneId)
  const withMru: TabWithLegacyPreview = {
    ...tab,
    paneMru: initializePaneMru(paneIds, tab.activePaneId),
  }
  return migratePreviewToLeaf(withMru)
}

/**
 * If a tab has legacy preview state (previewVisible=true with a kind/path/url),
 * add a corresponding leaf to the layout. This converts side previews into
 * layout leaves so they participate in drag/split/close like any other pane.
 */
export function migratePreviewToLeaf(tab: TabWithLegacyPreview): TerminalTab {
  if (!tab.previewVisible) return tab
  const { previewVisible, previewKind, previewAddress, previewUrl, ...rest } = tab
  void previewVisible
  const kind = previewKind
  if (kind !== 'files' && kind !== 'web') return rest

  // Generate a new paneId for the preview leaf.
  const newPaneId = 'leaf-' + randomId()
  const leaf: PaneLayout =
    kind === 'files'
      ? {
          type: 'leaf',
          kind: 'files',
          paneId: newPaneId,
          title: previewAddress || 'Files',
          ratio: 1,
          zoomed: false,
          path: previewAddress,
        }
      : {
          type: 'leaf',
          kind: 'web',
          paneId: newPaneId,
          title: previewUrl || 'Web',
          ratio: 1,
          zoomed: false,
          url: previewUrl,
        }

  // Wrap existing layout in a horizontal split with the preview on the right.
  const root = ensureSplitRoot(rest.layout)
  const newSplit: SplitPane = {
    type: 'split',
    id: genSplitId(),
    direction: 'horizontal',
    children: [root, leaf],
    ratios: [0.7, 0.3],
  }

  return {
    ...rest,
    layout: newSplit,
    paneMru: initializePaneMru([...getAllLeaves(newSplit).map((l) => l.paneId)], rest.activePaneId),
  }
}

/** Find a leaf node by paneId in the layout tree */
export function findLeaf(node: PaneLayout, paneId: string): LeafPane | null {
  if (node.type === 'leaf') return node.paneId === paneId ? node : null
  for (const child of node.children) {
    const found = findLeaf(child, paneId)
    if (found) return found
  }
  return null
}

/** Find the parent SplitPane that directly contains the given paneId */
export function findParentSplit(node: PaneLayout, paneId: string): SplitPane | null {
  if (node.type === 'leaf') return null
  for (const child of node.children) {
    if (child.type === 'leaf' && child.paneId === paneId) return node
    const found = findParentSplit(child, paneId)
    if (found) return found
  }
  return null
}

/** Check if a node is a split with only one child (collapsed split) */
export function isSingleChildSplit(node: PaneLayout): boolean {
  return node.type === 'split' && node.children.length === 1
}

/** Get all leaf nodes in order */
export function getAllLeaves(node: PaneLayout): LeafPane[] {
  if (node.type === 'leaf') return [node]
  return node.children.flatMap((c) => getAllLeaves(c))
}

/** Find the first leaf in the tree */
export function findFirstLeaf(node: PaneLayout): LeafPane {
  if (node.type === 'leaf') return node
  return findFirstLeaf(node.children[0])
}

/** Replace a leaf node by paneId with a new PaneLayout */
export function replaceLeaf(node: PaneLayout, paneId: string, replacement: PaneLayout): boolean {
  if (node.type === 'split') {
    for (let i = 0; i < node.children.length; i++) {
      const child = node.children[i]
      if (child.type === 'leaf' && child.paneId === paneId) {
        node.children[i] = replacement
        return true
      }
      if (replaceLeaf(child, paneId, replacement)) return true
    }
  }
  return false
}

/** Replace a specific node in the tree with another node */
export function replaceNode(
  root: PaneLayout,
  target: PaneLayout,
  replacement: PaneLayout
): boolean {
  if (root.type === 'split') {
    for (let i = 0; i < root.children.length; i++) {
      if (root.children[i] === target) {
        root.children[i] = replacement
        return true
      }
      if (replaceNode(root.children[i], target, replacement)) return true
    }
  }
  return false
}

/** Redistribute ratios equally among children of a split node */
export function redistributeRatios(split: SplitPane) {
  const n = split.children.length
  const ratio = 1 / n
  split.ratios = Array(n).fill(ratio)
  split.children.forEach((c) => {
    if (c.type === 'leaf') c.ratio = ratio
  })
}

/** Clear all zoomed states in the tree */
export function clearAllZoom(node: PaneLayout) {
  if (node.type === 'leaf') {
    node.zoomed = false
  } else {
    node.children.forEach((c) => clearAllZoom(c))
  }
}

/** Equalize all ratios recursively */
export function equalizeRecursive(node: PaneLayout) {
  if (node.type === 'leaf') return
  const n = node.children.length
  const ratio = 1 / n
  node.ratios = Array(n).fill(ratio)
  node.children.forEach((c) => {
    if (c.type === 'leaf') c.ratio = ratio
    else equalizeRecursive(c)
  })
}

/**
 * Remove a leaf from its parent split. If the parent ends up with one child,
 * collapse it by replacing the parent with the remaining child.
 * Returns the removed leaf, or null if not found.
 */
export function removeLeaf(root: PaneLayout, paneId: string): LeafPane | null {
  const parent = findParentSplit(root, paneId)
  if (!parent) {
    // The leaf is the root — can't remove
    if (root.type === 'leaf' && root.paneId === paneId) return root
    return null
  }

  const idx = parent.children.findIndex((c) => c.type === 'leaf' && c.paneId === paneId)
  if (idx === -1) return null

  const removed = parent.children.splice(idx, 1)[0] as LeafPane
  parent.ratios.splice(idx, 1)
  redistributeRatios(parent)

  // If only one child left, collapse the split
  // Note: when parent === root, replaceNode can't find root as its own child.
  // Callers should check for single-child root split after calling removeLeaf.
  if (parent.children.length === 1 && parent !== root) {
    const remaining = parent.children[0]
    replaceNode(root, parent, remaining)
  }

  return removed
}

/** Generate a stable ID for a SplitPane */
export function genSplitId(): string {
  return 's-' + randomId()
}

/** Map any position/axis direction string onto the axis union type.
 *
 * Backend `insert_subtree_into_layout` historically stored `"left"` /
 * `"right"` / `"top"` / `"bottom"` as the split `direction` field (now
 * normalized on write, but localStorage may still hold legacy values).
 * Frontend `SplitContainer` / `SplitDivider` only handle `"horizontal"` /
 * `"vertical"`, so we coerce here on read to self-heal stale data. */
function normalizeDirection(direction: string | undefined): 'horizontal' | 'vertical' {
  return direction === 'vertical' || direction === 'top' || direction === 'bottom'
    ? 'vertical'
    : 'horizontal'
}

/** Recursively ensure every split node has a valid axis direction. */
function normalizeSplitTree(layout: PaneLayout): void {
  if (layout.type !== 'split') return
  layout.direction = normalizeDirection(layout.direction)
  for (const child of layout.children) normalizeSplitTree(child)
}

/** Ensure a SplitPane has an id (for deserialized/migrated data) */
export function ensureSplitId(split: SplitPane): SplitPane {
  if (!split.id) split.id = genSplitId()
  normalizeSplitTree(split)
  return split
}

/** Wrap a leaf layout in a single-child split so the root is always a SplitPane */
export function ensureSplitRoot(layout: PaneLayout): SplitPane {
  if (layout.type === 'split') return ensureSplitId(layout)
  return {
    type: 'split',
    id: genSplitId(),
    direction: 'horizontal',
    children: [layout],
    ratios: [1.0],
  }
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

/**
 * Adopt a layout received from the server as a `PaneLayout`.
 *
 * On the wire a layout is `unknown`: the server stores the JSON its clients
 * last sent and keeps older snapshots as they were, so the type guarantees
 * nothing about the shape. The tree helpers above read `type`, `children` and
 * `paneId` without checking them, which is fine for layouts built here but
 * throws on a malformed payload. This is the one place those are checked
 * before a server layout is handed to them.
 *
 * It checks exactly what the helpers read and nothing more: a leaf needs a
 * string `paneId`, a split needs a `children` array of layouts. Anything they
 * could already walk is accepted as is (the same object comes back, not a
 * copy); anything else yields `null`, so a caller can fall back the same way
 * it does for an absent layout.
 */
export function parsePaneLayout(value: unknown): PaneLayout | null {
  if (!isPlainObject(value)) return null
  if (value.type === 'leaf') {
    return typeof value.paneId === 'string' ? (value as unknown as PaneLayout) : null
  }
  if (value.type === 'split' && Array.isArray(value.children)) {
    return value.children.every(parsePaneLayout) ? (value as unknown as PaneLayout) : null
  }
  return null
}
