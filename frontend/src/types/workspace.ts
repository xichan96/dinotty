import type { Workspace as WireWorkspace } from './generated'

/**
 * A workspace as the server sends it, plus `tab_badge`, a flag the UI keeps
 * for itself and never sends back. The wire shape is generated from the Rust
 * type.
 */
export type Workspace = WireWorkspace & {
  /** Per-workspace override for tab badge rendering. */
  tab_badge?: boolean
}
