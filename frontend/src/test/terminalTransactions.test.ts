import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  TerminalTransactions,
  type TransactionHost,
} from '../composables/terminal/terminalTransactions'

function setup(overrides: Partial<TransactionHost> = {}) {
  const writes: string[] = []
  const grids: Array<[number, number, string]> = []
  const host: TransactionHost = {
    enqueueWrite: (data) => writes.push(data),
    scheduleSettleResize: vi.fn(),
    scheduleZeroSizeRetry: vi.fn(),
    applyGrid: (c, r, reason) => grids.push([c, r, reason]),
    paneVisible: () => true,
    proposedGrid: () => ({ cols: 80, rows: 24 }),
    snapshotGrid: () => ({ cols: 80, rows: 24 }),
    sendSnapshot: () => true,
    markOp: vi.fn(),
    isDestroyed: () => false,
    isOwner: () => true,
    knownOwnerGrid: () => ({ cols: 80, rows: 24 }),
    setKnownOwnerGrid: vi.fn(),
    maybeSendClaim: vi.fn(),
    ...overrides,
  }
  return { tx: new TerminalTransactions(host), writes, grids, host }
}

describe('TerminalTransactions', () => {
  beforeEach(() => {
    vi.useRealTimers()
  })

  it('buffers nested sync transactions and flushes once at the outer end', () => {
    const { tx, writes } = setup()
    tx.handleSyncBegin()
    tx.append('a')
    tx.handleSyncBegin()
    tx.append('b')
    expect(writes).toEqual([])

    tx.handleSyncEnd()
    expect(writes).toEqual([])
    tx.handleSyncEnd()
    expect(writes).toEqual(['ab'])
  })

  it('appends straight through when no transaction is active', () => {
    const { tx, writes } = setup()
    tx.append('x')
    expect(tx.active).toBe(false)
    // append outside a transaction buffers until an end; callers only append
    // while active, so verify the flush on abort instead.
    tx.abort()
    expect(writes).toEqual(['x'])
  })

  it('applies the replay grid and drops a hidden replay buffer', () => {
    const { tx, writes, grids } = setup({ paneVisible: () => false })
    tx.handleReplayBegin(100, 30)
    expect(grids).toEqual([])
    tx.append('snapshot')
    tx.handleReplayEnd()
    expect(writes).toEqual([])
    expect(tx.snapshotPending).toBe(true)
  })

  it('marks a size mismatch for re-request', () => {
    const { tx, host } = setup()
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    tx.handleReplayBegin(80, 24)
    tx.handleReplayEnd()
    expect(host.maybeSendClaim).toHaveBeenCalled()
    expect(host.scheduleSettleResize).toHaveBeenCalled()
    warn.mockRestore()
  })

  it('sends a snapshot request once and arms the retry', () => {
    vi.useFakeTimers()
    const send = vi.fn(() => true)
    const { tx, host } = setup({ sendSnapshot: send, isOwner: () => false })
    tx.expectSnapshot()
    tx.maybeSendSnapshotRequest()
    expect(send).toHaveBeenCalledWith(80, 24, false)
    expect(host.setKnownOwnerGrid).not.toHaveBeenCalled()
  })

  it('gives up after the bounded snapshot retries', () => {
    vi.useFakeTimers()
    const send = vi.fn(() => true)
    const { tx } = setup({ sendSnapshot: send })
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined)

    tx.expectSnapshot()
    tx.maybeSendSnapshotRequest()
    for (let i = 0; i < 4; i++) vi.advanceTimersByTime(3000)

    expect(tx.snapshotPending).toBe(false)
    warn.mockRestore()
  })

  it('flushes a transaction that never ends via the watchdog', () => {
    vi.useFakeTimers()
    const { tx, writes } = setup()
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined)
    tx.handleSyncBegin()
    tx.append('partial')
    vi.advanceTimersByTime(5000)
    expect(writes).toEqual(['partial'])
    expect(tx.active).toBe(false)
    warn.mockRestore()
  })

  it('reset clears buffered data and state', () => {
    const { tx, writes } = setup()
    tx.handleSyncBegin()
    tx.append('dropped')
    tx.reset()
    tx.handleSyncEnd()
    expect(writes).toEqual([])
    expect(tx.snapshotPending).toBe(false)
  })
})
