// TabBar's per-tab context-menu items. Pure construction; actions are injected.
import {
  ArrowLeftToLine,
  ArrowRightToLine,
  ClipboardCopy,
  Copy,
  ExternalLink,
  Layers,
  Pencil,
  Save,
  Square,
} from 'lucide-vue-next'
import type { Component } from 'vue'
import { copyToClipboard } from './clipboard'
import { resolveResponsiveToastPosition } from './toastPosition'

export interface TabMenuItem {
  label: string
  icon: Component
  disabled?: boolean
  danger?: boolean
  action: () => void
}

export interface TabContextMenuDeps {
  tab: {
    paneId: string
    type: string
    singlePane?: boolean
    singlePaneId?: string
  }
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  tabs: any[]
  t: (key: string) => string
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  toast: any
  startEdit: (tab: any) => void
  labels: { workspace: string; left: string; right: string }
  disabled: { workspace: boolean; left: boolean; right: boolean }
  canDetach: boolean
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  confirmClose: (label: string, targets: any[]) => void
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  sideTabs: (side: 'left' | 'right') => any[] | null
  emitDetach: (paneId: string) => void
  emitCloseTabs: (ids: string[]) => void
  emitSaveTemplate: (paneId: string) => void
  emitClose: (paneId: string) => void
}

export function buildTabContextItems(deps: TabContextMenuDeps): TabMenuItem[] {
  const { tab, t } = deps
  const items: TabMenuItem[] = [
    {
      label: t('palette.rename'),
      icon: Pencil,
      action: () => deps.startEdit(tab),
    },
    ...(deps.canDetach
      ? [
          {
            label: t('tab.detachToWindow'),
            icon: ExternalLink,
            action: () => deps.emitDetach(tab.paneId),
          },
        ]
      : []),
    {
      label: deps.labels.workspace,
      icon: Layers,
      disabled: deps.disabled.workspace,
      action: () =>
        deps.confirmClose(
          deps.labels.workspace,
          deps.tabs.filter((t) => t.type !== 'plugin')
        ),
    },
    {
      label: deps.labels.left,
      icon: ArrowLeftToLine,
      disabled: deps.disabled.left,
      action: () => {
        const targets = deps.sideTabs('left')
        if (targets === null) return
        deps.confirmClose(deps.labels.left, targets)
      },
    },
    {
      label: deps.labels.right,
      icon: ArrowRightToLine,
      disabled: deps.disabled.right,
      action: () => {
        const targets = deps.sideTabs('right')
        if (targets === null) return
        deps.confirmClose(deps.labels.right, targets)
      },
    },
    {
      label: t('palette.saveAsTemplate'),
      icon: Save,
      disabled: tab.type !== 'terminal',
      action: () => deps.emitSaveTemplate(tab.paneId),
    },
    {
      label: t('overview.copyTabId'),
      icon: ClipboardCopy,
      action: () => {
        void copyToClipboard(tab.paneId)
        deps.toast.success(t('overview.tabIdCopied'), {
          position: resolveResponsiveToastPosition(),
        })
      },
    },
    ...(tab.singlePane && tab.singlePaneId
      ? [
          {
            label: t('overview.copyPaneId'),
            icon: Copy,
            action: () => {
              void copyToClipboard(tab.singlePaneId!)
              deps.toast.success(t('overview.paneIdCopied'), {
                position: resolveResponsiveToastPosition(),
              })
            },
          },
        ]
      : []),
    {
      label: t('overview.closeTab'),
      icon: Square,
      danger: true,
      action: () => deps.emitClose(tab.paneId),
    },
  ]
  return items
}
