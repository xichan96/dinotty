// Inline tab-title editing: start/commit/cancel and outside-click dismissal.
import { nextTick, ref } from 'vue'
import { singleElRef } from '../../utils/singleElRef'

interface EditableTab {
  paneId: string
  type: string
  title: string
}

export interface TabRenameDeps {
  emitRename: (paneId: string, title: string) => void
  focusAfterEdit: () => void
  addOutsideMouseDown: (handler: (event: MouseEvent) => void) => void
  removeOutsideMouseDown: (handler: (event: MouseEvent) => void) => void
  outsideMouseDown: (event: MouseEvent) => void
}

export function useTabRename(deps: TabRenameDeps) {
  const editingPaneId = ref<string | null>(null)
  const editValue = ref('')
  const editInputRef = ref<HTMLInputElement | null>(null)
  const setEditInput = singleElRef(editInputRef)

  function finishEdit(paneId: string) {
    if (editingPaneId.value !== paneId) return
    const val = editValue.value.trim()
    editingPaneId.value = null
    deps.removeOutsideMouseDown(deps.outsideMouseDown)
    if (val) deps.emitRename(paneId, val)
  }

  function finishEditIfAny() {
    if (editingPaneId.value != null) finishEdit(editingPaneId.value)
  }

  function startEdit(tab: EditableTab) {
    if (tab.type !== 'terminal') return
    editingPaneId.value = tab.paneId
    editValue.value = tab.title
    deps.addOutsideMouseDown(deps.outsideMouseDown)
    nextTick(() => {
      const input = editInputRef.value
      if (input) {
        input.focus()
        input.select()
      }
    })
  }

  function commitEdit(paneId: string) {
    finishEdit(paneId)
    deps.focusAfterEdit()
  }

  function cancelEdit() {
    editingPaneId.value = null
    deps.removeOutsideMouseDown(deps.outsideMouseDown)
    deps.focusAfterEdit()
  }

  return {
    editingPaneId,
    editValue,
    setEditInput,
    startEdit,
    finishEdit,
    finishEditIfAny,
    commitEdit,
    cancelEdit,
  }
}
