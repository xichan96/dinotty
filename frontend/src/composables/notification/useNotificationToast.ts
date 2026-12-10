import { h } from 'vue'
import { TYPE } from 'vue-toastification'
import type { ToastInterface } from 'vue-toastification'
import { useI18n } from '../settings/useI18n'
import type { NotificationItem, NotificationType } from './notificationTypes'

const toastTypeMap: Record<NotificationType, any> = {
  info: TYPE.INFO,
  success: TYPE.SUCCESS,
  warning: TYPE.WARNING,
  error: TYPE.ERROR,
  urgent: TYPE.ERROR,
}

// Toast instance must be captured from a component setup context (App.vue) and
// injected here - vue-toastification v2's useToast() called outside component
// context returns an interface that doesn't reach the mounted container reliably.
type ToastID = ReturnType<ToastInterface>
type ToastInstance = ((content: any, options?: any) => ToastID) & {
  dismiss(id: ToastID): void
}
type LegacyToastInstance = (content: any, options?: any) => void
type StoredToastInstance = ((content: any, options?: any) => ToastID | void) & {
  dismiss?: (id: ToastID) => void
}

let toastInstance: StoredToastInstance | null = null

export function setToastInstance(toast: ToastInstance | LegacyToastInstance | null) {
  toastInstance = toast
  return () => {
    if (toastInstance === toast) toastInstance = null
  }
}

export function resetToastInstanceForTest() {
  toastInstance = null
}

export interface NotificationToastContext {
  goToPane: ((paneId: string) => void) | null
  openPanel: () => void
}

export function showNotificationToast(
  item: NotificationItem,
  retire: () => void,
  ctx: NotificationToastContext
) {
  if (!toastInstance) {
    console.warn(
      '[notification] toast instance not set; call setToastInstance() from App.vue setup'
    )
    return
  }
  const toast = toastInstance
  const { t } = useI18n()
  const paneId = item.paneId
  let dismissToast: (() => void) | undefined
  let closed = false
  let dismissRequested = false
  const children = [
    item.title ? h('strong', { class: 'notif-toast-title' }, item.title) : null,
    h('span', { class: 'notif-toast-body' }, item.body),
    paneId
      ? h(
          'button',
          {
            class: 'notif-toast-btn',
            onClick: () => {
              dismissToast?.()
              if (ctx.goToPane) {
                ctx.goToPane(paneId)
              } else {
                ctx.openPanel()
              }
            },
          },
          t('notification.goTo')
        )
      : null,
    h(
      'button',
      {
        class: 'notif-toast-btn',
        onClick: () => {
          dismissToast?.()
          ctx.openPanel()
        },
      },
      t('notification.viewAll')
    ),
  ].filter(Boolean)
  const content = h('div', { class: 'notif-toast-content' }, children)
  const id = toast(content, {
    type: toastTypeMap[item.type] ?? TYPE.INFO,
    timeout: item.type === 'urgent' ? 8000 : 5000,
    onClose: () => {
      if (closed) return
      closed = true
      retire()
    },
  })
  if (id !== undefined && 'dismiss' in toast && typeof toast.dismiss === 'function') {
    dismissToast = () => {
      if (closed || dismissRequested) return
      dismissRequested = true
      toast.dismiss?.(id)
    }
  }
  return dismissToast
}
