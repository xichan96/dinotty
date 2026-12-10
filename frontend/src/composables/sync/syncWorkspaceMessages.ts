import type {
  SyncWorkspaceList,
  SyncWorkspaceCreated,
  SyncWorkspaceUpdated,
  SyncWorkspaceDeleted,
  SyncWorkspaceActivated,
  SyncWorkspaceReordered,
} from '../../types/protocol'
import { toActiveWorkspaceId } from '../workspace/useWorkspaces'
import { markWorkspaceListReceived } from './syncEventBus'
import type { SyncContext } from './syncContext'

/** Workspace-family sync messages; see `syncTabMessages` for the pattern. */

export function applyWorkspaceList(ctx: SyncContext, msg: SyncWorkspaceList): void {
  ctx.workspaces.value = msg.workspaces
  ctx.activeWorkspaceId.value = toActiveWorkspaceId(msg.active_workspace_id)
  if (markWorkspaceListReceived()) void ctx.newTab()
}

export function applyWorkspaceCreated(ctx: SyncContext, msg: SyncWorkspaceCreated): void {
  if (!ctx.workspaces.value.find((w) => w.id === msg.workspace.id)) {
    ctx.workspaces.value.push(msg.workspace)
  }
}

export function applyWorkspaceUpdated(ctx: SyncContext, msg: SyncWorkspaceUpdated): void {
  const idx = ctx.workspaces.value.findIndex((w) => w.id === msg.workspace.id)
  if (idx >= 0) ctx.workspaces.value[idx] = msg.workspace
}

export function applyWorkspaceDeleted(ctx: SyncContext, msg: SyncWorkspaceDeleted): void {
  ctx.workspaces.value = ctx.workspaces.value.filter((w) => w.id !== msg.id)
  if (ctx.activeWorkspaceId.value === msg.id) {
    ctx.activeWorkspaceId.value = null
  }
  // Fallback for clients that missed the per-tab clears: drop explicit
  // assignments (terminal and plugin tabs alike) pointing at the deleted
  // workspace so they fall back to derived attribution.
  let cleared = false
  for (const tab of ctx.tabs.value) {
    if (tab.workspaceId === msg.id) {
      tab.workspaceId = undefined
      cleared = true
    }
  }
  if (cleared) ctx.persist()
}

export function applyWorkspaceActivated(ctx: SyncContext, msg: SyncWorkspaceActivated): void {
  if (ctx.detached) return
  ctx.activeWorkspaceId.value = toActiveWorkspaceId(msg.id)
}

export function applyWorkspaceReordered(ctx: SyncContext, msg: SyncWorkspaceReordered): void {
  for (let i = 0; i < msg.ids.length; i++) {
    const ws = ctx.workspaces.value.find((w) => w.id === msg.ids[i])
    if (ws) ws.order = i
  }
  ctx.workspaces.value.sort((a, b) => a.order - b.order)
}
