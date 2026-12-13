import type { NotificationItem, NotificationType } from './notificationTypes'

export const NOTIFICATION_SESSION_HISTORY_KEY = 'dinotty_notification_history_v1'

const notificationTypes = new Set<NotificationType>([
  'info',
  'success',
  'warning',
  'error',
  'urgent',
])

function parseNotificationSessionHistory(raw: string | null): NotificationItem[] {
  if (raw === null) return []
  try {
    const parsed: unknown = JSON.parse(raw)
    if (!Array.isArray(parsed)) return []
    return parsed.slice(0, 100).flatMap((value): NotificationItem[] => {
      if (typeof value !== 'object' || value === null) return []
      const item = value as Record<string, unknown>
      if (
        typeof item.id !== 'string' ||
        !notificationTypes.has(item.type as NotificationType) ||
        (item.title !== null && typeof item.title !== 'string') ||
        typeof item.body !== 'string' ||
        typeof item.timestamp !== 'number' ||
        !Number.isFinite(item.timestamp) ||
        (item.source !== undefined && item.source !== 'terminal' && item.source !== 'plugin') ||
        (item.paneId !== undefined && typeof item.paneId !== 'string') ||
        (item.eventSeq !== undefined && typeof item.eventSeq !== 'string') ||
        (item.notifId !== undefined && typeof item.notifId !== 'string') ||
        (item.epoch !== undefined && typeof item.epoch !== 'string')
      )
        return []
      return [
        {
          id: item.id,
          type: item.type as NotificationType,
          paneId: item.paneId as string | undefined,
          title: item.title,
          body: item.body,
          timestamp: item.timestamp,
          source: item.source as NotificationItem['source'],
          eventSeq: item.eventSeq as string | undefined,
          notifId: item.notifId as string | undefined,
          epoch: item.epoch as string | undefined,
        },
      ]
    })
  } catch {
    return []
  }
}

export function loadNotificationSessionHistory(): NotificationItem[] {
  if (typeof sessionStorage === 'undefined') return []
  try {
    const raw = sessionStorage.getItem(NOTIFICATION_SESSION_HISTORY_KEY)
    const items = parseNotificationSessionHistory(raw)
    if (raw !== null && items.length === 0) {
      sessionStorage.removeItem(NOTIFICATION_SESSION_HISTORY_KEY)
    }
    return items
  } catch {
    return []
  }
}

export function persistNotificationSessionHistory(items: NotificationItem[]) {
  if (typeof sessionStorage === 'undefined') return
  try {
    if (items.length === 0) {
      sessionStorage.removeItem(NOTIFICATION_SESSION_HISTORY_KEY)
      return
    }
    sessionStorage.setItem(
      NOTIFICATION_SESSION_HISTORY_KEY,
      JSON.stringify(
        items.map(
          ({ id, type, paneId, title, body, timestamp, source, eventSeq, notifId, epoch }) => ({
            id,
            type,
            paneId,
            title,
            body,
            timestamp,
            source,
            eventSeq,
            notifId,
            epoch,
          })
        )
      )
    )
  } catch {
    // Session storage is an optional reload bridge. The authoritative ledger and
    // the panel's clear-all recovery path remain available when it is blocked.
  }
}
