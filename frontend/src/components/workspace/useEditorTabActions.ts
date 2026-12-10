import { uiConfirm } from '../../composables/ui/useConfirm'
import { savedTabs, tabsExcept, tabsRightOf, type EditorTab } from '../../types/editorTabs'
import type { EditorLeafPane } from '../../types/editorPane'
import type { TabBufferStore } from '../../composables/layout/useTabBufferStore'
import type { TabMenuCommand } from './EditorTabContextMenu.vue'

type Translate = (key: string, params?: Record<string, string | number>) => string

/**
 * Close/context-menu commands for one editor pane's tab strip. Dirty buffers
 * are confirmed before closing; everything is reported back through callbacks.
 */
export function useEditorTabActions(options: {
  leaf: () => EditorLeafPane
  t: Translate
  buffers: TabBufferStore
  onCloseTab: (leafId: string, tabId: string) => void
  onCloseTabs: (leafId: string, tabIds: string[]) => void
  onSetTabPreview: (leafId: string, tabId: string, preview: boolean) => void
  onCopyTabPath: (leafId: string, tabId: string) => void
}) {
  const { leaf, t, buffers, onCloseTab, onCloseTabs, onSetTabPreview, onCopyTabPath } = options

  function baseName(path: string): string {
    return path.split('/').pop() || path
  }

  function requestCloseTab(tabId: string): void {
    const tab = leaf().tabs.find((item) => item.id === tabId)
    if (!tab) return
    if (!buffers.isDirty(tab)) {
      onCloseTab(leaf().id, tabId)
      return
    }
    void uiConfirm(t('editorTabs.confirmClose', { name: baseName(tab.filePath) }), {
      title: t('editorTabs.confirmCloseTitle'),
      confirmText: t('editorTabs.discardClose'),
      cancelText: t('filePreview.cancel'),
    }).then((ok) => {
      if (ok) onCloseTab(leaf().id, tabId)
    })
  }

  function closeMany(tabs: EditorTab[], title: string): void {
    if (!tabs.length) return
    const dirty = tabs.filter((tab) => buffers.isDirty(tab)).length
    const run = () =>
      onCloseTabs(
        leaf().id,
        tabs.map((tab) => tab.id)
      )
    if (!dirty) {
      run()
      return
    }
    void uiConfirm(t('editorTabs.confirmCloseMany', { count: tabs.length, dirty }), {
      title,
      confirmText: t('editorTabs.discardClose'),
      cancelText: t('filePreview.cancel'),
    }).then((ok) => {
      if (ok) run()
    })
  }

  function onTabCommand(tabId: string, command: TabMenuCommand): void {
    const tab = leaf().tabs.find((item) => item.id === tabId)
    if (!tab) return
    switch (command) {
      case 'close':
        requestCloseTab(tabId)
        break
      case 'toggle-preview':
        onSetTabPreview(leaf().id, tabId, !tab.preview)
        break
      case 'close-others':
        closeMany(tabsExcept(leaf(), tabId), t('editorTabs.closeOthers'))
        break
      case 'close-right':
        closeMany(tabsRightOf(leaf(), tabId), t('editorTabs.closeRight'))
        break
      case 'close-saved': {
        const saved = savedTabs(leaf(), (item) => buffers.isDirty(item))
        if (saved.length)
          onCloseTabs(
            leaf().id,
            saved.map((item) => item.id)
          )
        break
      }
      case 'copy-path':
        onCopyTabPath(leaf().id, tabId)
        break
    }
  }

  return { requestCloseTab, onTabCommand }
}
