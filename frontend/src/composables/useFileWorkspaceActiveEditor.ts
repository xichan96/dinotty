// Live state of the active editor pane for the file workspace preview.
import { computed, ref, watch, type Ref } from 'vue'
import { getEditorPaneState } from './useEditorRegistry'
import type { useEditorSplit } from './useEditorSplit'

type EditorSplit = ReturnType<typeof useEditorSplit>

export function useFileWorkspaceActiveEditor(editorSplit: EditorSplit) {
  // Live state of the active pane, exposed by EditorPane via the registry.
  const activeHandle = computed(() => {
    const leafId = editorSplit.activeLeaf.value?.id
    return leafId ? getEditorPaneState(leafId) : null
  })
  const activeDirty = computed(() => activeHandle.value?.isDirty() ?? false)
  const activeEditorText = computed({
    get: () => activeHandle.value?.editorText.value ?? '',
    set: (v: string) => {
      const state = activeHandle.value
      if (state) state.editorText.value = v
    },
  })
  const activeEditorBaseline = computed({
    get: () => activeHandle.value?.editorBaseline.value ?? '',
    set: (v: string) => {
      const state = activeHandle.value
      if (state) state.editorBaseline.value = v
    },
  })
  // Mirror of the active pane's meta for ops/context-menu plumbing that still
  // consumes a single ref. Never written back to the pane.
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const meta = ref<any | null>(null)
  watch(
    [activeHandle, () => activeHandle.value?.meta.value],
    () => {
      meta.value = activeHandle.value?.meta.value ?? null
    },
    { immediate: true }
  )
  return { activeHandle, activeDirty, activeEditorText, activeEditorBaseline, meta }
}
