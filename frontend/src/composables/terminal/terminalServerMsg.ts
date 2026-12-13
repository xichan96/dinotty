import type { Terminal as XTerm } from '@xterm/xterm'
import type { ServerMsg } from '../../types/protocol'
import { t } from '../settings/useI18n'
import type { TerminalTransactions } from './terminalTransactions'
import type { TerminalWritePump } from './terminalWritePump'
import type { TerminalOwnership } from './terminalOwnership'
import type { TerminalGrid } from './terminalGrid'

/** Host callbacks used while routing a message from the session server. */
export interface TerminalServerMsgDeps {
  tx: () => TerminalTransactions
  pump: () => TerminalWritePump
  grid: () => TerminalGrid
  own: () => TerminalOwnership
  xterm: () => XTerm | null
  disconnect: () => void
  showExit: () => void
  showError: (message: string) => void
  onRawOutput: (data: string) => void
  onShellInfo: (shell: string) => void
  onSessionExit: () => void
  onDisconnect: () => void
  setShellType: (shell: string) => void
  setSuppressTitleChange: (value: boolean) => void
  isSessionExited: () => boolean
  setSessionExited: (value: boolean) => void
}

export function dispatchTerminalServerMsg(msg: ServerMsg, deps: TerminalServerMsgDeps): void {
  if (msg.type === 'output') {
    if (deps.tx().active) {
      deps.tx().append(msg.data)
    } else {
      deps.pump().enqueue(msg.data)
    }
    deps.onRawOutput(msg.data)
  } else if (msg.type === 'shell_info') {
    deps.setShellType(msg.shell_type)
    deps.onShellInfo(msg.shell_type)
  } else if (msg.type === 'session_error') {
    handleSessionError(msg.code, deps)
  } else if (msg.type === 'reconnected') {
    deps.setSuppressTitleChange(true)
    deps.xterm()?.reset()
    deps.setSuppressTitleChange(false)
    // Reset the pump and transaction: a prior stall may have stranded the
    // pump, and the server does not replay sync_active across reconnect.
    deps.pump().reset()
    deps.tx().reset()
    // Owe a snapshot_request; suppress resizes until replay_end lands.
    deps.tx().expectSnapshot()
    // Re-resolve ownership: only a visible AND focused attach claims.
    deps.own().setReconnected(deps.own().shouldClaimOnAttach(), msg.cols, msg.rows)
    deps.pump().pin()
    if (deps.own().isOwner) deps.grid().doFitAndResize(true)
    else deps.grid().applyOwnerGrid()
    deps.tx().maybeSendSnapshotRequest()
    deps.grid().scheduleSettleResize()
  } else if (msg.type === 'resize') {
    // Server breaks sync before broadcasting Resize; flush any residual
    // transaction so buffered bytes land before the geometry change.
    if (deps.tx().active) deps.tx().abort()
    deps.grid().followPeerResize(msg.cols, msg.rows)
  } else if (msg.type === 'session_exit') {
    handleSessionExit(deps)
  } else if (msg.type === 'sync_begin') {
    deps.tx().handleSyncBegin()
  } else if (msg.type === 'sync_end') {
    deps.tx().handleSyncEnd()
  } else if (msg.type === 'replay_begin') {
    deps.tx().handleReplayBegin(msg.cols, msg.rows)
  } else if (msg.type === 'replay_end') {
    deps.tx().handleReplayEnd()
  }
}

function handleSessionExit(deps: TerminalServerMsgDeps): void {
  if (deps.isSessionExited()) return
  deps.setSessionExited(true)
  deps.showExit()
  deps.onSessionExit()
}

function handleSessionError(code: string, deps: TerminalServerMsgDeps): void {
  deps.setSessionExited(true)
  const key = `terminal.sessionError.${code}`
  const translated = t(key)
  deps.showError(translated === key ? code : translated)
  deps.disconnect()
  deps.onDisconnect()
}
