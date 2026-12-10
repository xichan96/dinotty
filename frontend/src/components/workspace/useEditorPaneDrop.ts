import { computed, ref } from 'vue'
import type { DropPosition } from '../../types/pane'
import type { EditorDropPosition } from '../../composables/workspace/useEditorSplit'
import {
  endTabDrag,
  getTabDrag,
  isTabDragEvent,
  tabDropPosition,
} from '../../composables/workspace/useEditorTabDrag'

type Translate = (key: string) => string

/**
 * Drop-zone hit testing and drag-over state for one editor pane. Emits the
 * resolved drop back to the pane owner so the pane component stays a thin view.
 */
export function useEditorPaneDrop(options: {
  leafId: () => string
  t: Translate
  onMoveTab: (sourceLeafId: string, tabId: string, targetLeafId: string) => void
  onSplitTab: (
    sourceLeafId: string,
    tabId: string,
    targetLeafId: string,
    position: Exclude<EditorDropPosition, 'center'>
  ) => void
  onFileDrop: (leafId: string, rel: string, position: DropPosition) => void
}) {
  const { leafId, t, onMoveTab, onSplitTab, onFileDrop } = options
  const dropZone = ref<DropPosition | null>(null)
  const draggingTab = ref(false)

  const dropHint = computed(() => {
    if (draggingTab.value) {
      return dropZone.value === 'center' ? t('editorTabs.dropMoveHere') : t('editorTabs.dropSplit')
    }
    return dropZone.value === 'center' ? t('filePreview.dropReplace') : t('filePreview.dropSplit')
  })

  function getDropPosition(ev: DragEvent): DropPosition {
    const el = ev.currentTarget as HTMLElement
    const rect = el.getBoundingClientRect()
    const x = ev.clientX - rect.left
    const y = ev.clientY - rect.top
    const edge = Math.min(Math.min(rect.width, rect.height) * 0.25, 40)
    if (x < edge) return 'left'
    if (x > rect.width - edge) return 'right'
    if (y < edge) return 'top'
    if (y > rect.height - edge) return 'bottom'
    return 'center'
  }

  function isTreeMoveDrag(ev: DragEvent): boolean {
    const types = ev.dataTransfer?.types
    if (!types) return false
    return types.includes
      ? types.includes('application/x-tree-move')
      : (types as any).contains('application/x-tree-move')
  }

  function onPaneDragOver(ev: DragEvent) {
    if (isTabDragEvent(ev)) {
      const drag = getTabDrag()
      if (!drag) return
      ev.dataTransfer!.dropEffect = 'move'
      draggingTab.value = true
      const position = tabDropPosition(
        (ev.currentTarget as HTMLElement).getBoundingClientRect(),
        ev.clientX,
        ev.clientY
      )
      dropZone.value = drag.leafId === leafId() && position === 'center' ? null : position
      return
    }
    if (!isTreeMoveDrag(ev)) return
    draggingTab.value = false
    ev.dataTransfer!.dropEffect = 'copy'
    dropZone.value = getDropPosition(ev)
  }

  function onPaneDragLeave(ev: DragEvent) {
    const next = ev.relatedTarget as Node | null
    if (next && (ev.currentTarget as HTMLElement).contains(next)) return
    dropZone.value = null
    draggingTab.value = false
  }

  function onPaneDrop(ev: DragEvent) {
    const position = dropZone.value ?? getDropPosition(ev)
    dropZone.value = null
    draggingTab.value = false

    if (isTabDragEvent(ev)) {
      const drag = getTabDrag()
      if (!drag) return
      endTabDrag()
      if (position === 'center') {
        if (drag.leafId !== leafId()) {
          onMoveTab(drag.leafId, drag.tabId, leafId())
        }
        return
      }
      onSplitTab(
        drag.leafId,
        drag.tabId,
        leafId(),
        position as Exclude<EditorDropPosition, 'center'>
      )
      return
    }

    const rel = ev.dataTransfer?.getData('application/x-tree-move')
    if (!rel) return
    onFileDrop(leafId(), rel, position)
  }

  return { dropZone, dropHint, onPaneDragOver, onPaneDragLeave, onPaneDrop }
}
