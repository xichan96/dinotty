import type { Severity } from '../../types/generated'

/** A notification's severity, on the wire and in the UI. */
export type NotificationType = Severity

export interface NotificationItem {
  id: string
  type: NotificationType
  paneId?: string
  title: string | null
  body: string
  timestamp: number
  source?: 'terminal' | 'plugin'
  eventSeq?: string
  notifId?: string
  epoch?: string
  presentationIdentity?: { kind: 'pane' | 'notif'; id: string }
}

const SEVERITY_RANK: Record<NotificationType, number> = {
  info: 0,
  success: 1,
  warning: 2,
  error: 3,
  urgent: 4,
}

export function severityRank(type: NotificationType): number {
  return SEVERITY_RANK[type] ?? 0
}
