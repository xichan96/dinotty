export const PREVIEW_TOOLBAR_IDS = [
  'broadcast',
  'new_tab',
  'plugins',
  'files',
  'web',
  'reload',
  'settings',
  'notifications',
] as const

export const TOGGLEABLE_PREVIEW_TOOLBAR_IDS = ['files', 'web'] as const

export type PreviewToolbarId = (typeof PREVIEW_TOOLBAR_IDS)[number]

export interface PreviewToolbarItem {
  id: PreviewToolbarId
  visible: boolean
}

export function isPreviewToolbarItemToggleable(id: PreviewToolbarId): boolean {
  return (TOGGLEABLE_PREVIEW_TOOLBAR_IDS as readonly string[]).includes(id)
}

/**
 * Settings are user-editable and older servers do not include this field.
 * Keep the toolbar usable in either case, while preserving a valid custom order.
 */
export function normalizePreviewToolbarItems(items: unknown): PreviewToolbarItem[] {
  const result: PreviewToolbarItem[] = []
  const seen = new Set<PreviewToolbarId>()

  if (Array.isArray(items)) {
    for (const item of items) {
      if (
        !item ||
        typeof item !== 'object' ||
        !('id' in item) ||
        !PREVIEW_TOOLBAR_IDS.includes(item.id as PreviewToolbarId) ||
        seen.has(item.id as PreviewToolbarId)
      ) {
        continue
      }
      const { id, visible } = item as { id: PreviewToolbarId; visible?: unknown }
      seen.add(id)
      result.push({ id, visible: isPreviewToolbarItemToggleable(id) ? visible !== false : true })
    }
  }

  for (const id of PREVIEW_TOOLBAR_IDS) {
    if (!seen.has(id)) result.push({ id, visible: true })
  }

  return result
}

/** Split normalized items into the visible button row and the overflow menu. */
export function splitPreviewToolbarItems(items: PreviewToolbarItem[]): {
  visible: PreviewToolbarItem[]
  hidden: PreviewToolbarItem[]
} {
  return {
    visible: items.filter((item) => item.visible),
    hidden: items.filter((item) => (item.id === 'files' || item.id === 'web') && !item.visible),
  }
}

/** Localized title for one toolbar slot. */
export function previewToolbarLabel(id: PreviewToolbarId, t: (key: string) => string): string {
  switch (id) {
    case 'broadcast':
      return t('settings.previewToolbar.broadcast')
    case 'new_tab':
      return t('settings.previewToolbar.newTab')
    case 'plugins':
      return t('settings.previewToolbar.plugins')
    case 'files':
      return t('previewPanel.switchFiles')
    case 'web':
      return t('previewPanel.switchWeb')
    case 'reload':
      return t('app.reload')
    case 'settings':
      return t('app.settings')
    case 'notifications':
      return t('notification.title')
  }
}
