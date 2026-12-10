import { vi } from 'vitest'

export function memoryStorage(): Storage {
  const values = new Map<string, string>()
  return {
    get length() {
      return values.size
    },
    clear: () => values.clear(),
    getItem: (key: string) => values.get(key) ?? null,
    key: (index: number) => [...values.keys()][index] ?? null,
    removeItem: (key: string) => values.delete(key),
    setItem: (key: string, value: string) => values.set(key, String(value)),
  }
}

export function pane(paneId: string, latestEventSeq: string, readThroughSeq = '0') {
  return {
    paneId,
    latestEventSeq,
    readThroughSeq,
    firstUnreadAt: 100,
    severity: latestEventSeq === readThroughSeq ? null : 'warning',
  }
}

export function snapshot(
  revision: string,
  panes = [] as ReturnType<typeof pane>[],
  notifs = [] as Array<{ notifId: string; read: boolean | null; removed?: true }>
) {
  return { type: 'snapshot', epoch: 'epoch-a', revision, panes, notifs }
}

export function delta(
  revision: string,
  panes = [] as Array<
    | ReturnType<typeof pane>
    | {
        paneId: string
        latestEventSeq: null
        readThroughSeq: null
        firstUnreadAt: null
        severity: null
        removed: true
      }
  >,
  notifs = [] as Array<{ notifId: string; read: boolean | null; removed?: true }>
) {
  return { type: 'state_delta', epoch: 'epoch-a', revision, panes, notifs }
}

export function raised(overrides: Record<string, unknown> = {}) {
  return {
    type: 'notify',
    v: 1,
    pane_id: 'pane-a',
    title: null,
    body: 'done',
    notification_type: 'info',
    eventSeq: '1',
    occurredAt: 100,
    severity: 'info',
    ...overrides,
  }
}

export function createToastSpy() {
  let nextId = 0
  const toast = vi.fn((_content: any, _options?: any) => `toast-${++nextId}`)
  return Object.assign(toast, { dismiss: vi.fn() })
}