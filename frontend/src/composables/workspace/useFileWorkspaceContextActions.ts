// Context-menu bookmark/open-to-side actions for the file workspace preview.
import type { Ref } from 'vue'

export interface FileWorkspaceContextDeps {
  contextMenu: Ref<{ rel: string; isDir: boolean } | null>
  selectedRel: Ref<string | null>
  closeContextMenu: () => void
  toggleBookmark: (name: string, path: string, isDir: boolean) => void
  absolutePath: (rel: string) => string
  openInNewPane: (rel: string, isDir: boolean) => void
}

export function useFileWorkspaceContextActions(deps: FileWorkspaceContextDeps) {
  function ctxToggleBookmark() {
    if (!deps.contextMenu.value) return
    const { rel, isDir } = deps.contextMenu.value
    deps.closeContextMenu()
    const targetRel = rel || deps.selectedRel.value
    if (!targetRel) return
    const name = targetRel.split('/').pop() || targetRel
    deps.toggleBookmark(name, deps.absolutePath(targetRel), isDir)
  }

  function ctxOpenToSide() {
    const rel = deps.contextMenu.value?.rel || deps.selectedRel.value
    if (!rel) return
    const isDir = deps.contextMenu.value?.isDir ?? false
    deps.closeContextMenu()
    deps.openInNewPane(rel, isDir)
  }

  return { ctxToggleBookmark, ctxOpenToSide }
}
