// FileWorkspacePreview shell wiring: state persistence, workspace navigator,
// lifecycle listeners, drag/drop guards, swipe actions and focus/path helpers.
import { onBeforeUnmount, onMounted, watch, type Ref } from 'vue'
import { registerWorkspaceNavigator, unregisterWorkspaceNavigator } from '../../lsp/workspaceNavigator'
import { copyToClipboard } from '../../utils/clipboard'
import { withWorkspaceErrorRel } from './useFileWorkspaceBoot'
type EditorSplitState = ReturnType<typeof import('./useEditorSplit').useEditorSplit>

export interface FileWorkspaceShellDeps {
  paneId: Ref<string>
  visible: Ref<boolean>
  inLeaf: Ref<boolean>
  isWindow: Ref<boolean>
  apiPaneId: Ref<string>
  cwdLabel: Ref<string>
  selectedRel: Ref<string | null>
  rootEl: Ref<HTMLElement | null>
  bodyRef: Ref<HTMLElement | null>
  layout: {
    onResize: () => void
    clampTreePaneWidth: (el: HTMLElement | null) => void
  }
  ops: {
    absolutePath: (rel: string) => string
    setActiveWorkspace: () => void
    teardownWorkspaceDragDrop: () => void
    clearActiveWorkspace: () => void
  }
  editorSplit: EditorSplitState
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  setEditorSplitForCursorGroup: (state: any) => void
  setActiveLeaf: (leafId: string | null) => void
  leftViewMode: Ref<unknown>
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  captureState: () => any
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  saveFileWorkspaceState: (paneId: string, state: any) => void
  boot: () => Promise<void>
  restoreLeftView: () => void
  takePendingFileReveal: (paneId: string) => { path: string; line?: number; column?: number } | null
  openFromTerminalFromBoot: (path: string, resolvePaneId?: string) => Promise<string | null>
  scrollSelectedIntoView: () => Promise<void>
  previewErr: Ref<{ rel?: string } | null>
  reloadAll: () => Promise<void>
  childCache: Ref<Record<string, unknown>>
  ensureChildren: (rel: string) => Promise<void>
  revealFileAt: (rel: string, line: number, column?: number) => void
  onSearchOpenFile: (rel: string, line: number) => Promise<void>
  selectFilePinned: (rel: string) => void
  recentDropdownOpen: Ref<boolean>
  emitClose: () => void
  hasContextMenu: () => boolean
  closeContextMenu: () => void
  getApiBase: () => Promise<unknown>
  disconnectTreeWatch: () => void
  onWorkspaceSearchKeydown: (event: KeyboardEvent) => void
  lastTreePointerTs: Ref<number>
  markWorkspaceDragEnter: () => void
  markWorkspaceDrop: (event: DragEvent) => void
}

export function useFileWorkspaceShell(deps: FileWorkspaceShellDeps) {
  /** Persist pane state with the left-list mode (boot's capture is unaware). */
  function saveStateFor(paneId: string) {
    const state = deps.captureState()
    state.leftView = deps.leftViewMode.value
    deps.saveFileWorkspaceState(paneId, state)
  }

  async function openFromTerminal(
    path: string,
    reveal?: { line?: number; column?: number },
    resolvePaneId?: string
  ): Promise<void> {
    const rel = await deps.openFromTerminalFromBoot(path, resolvePaneId)
    await deps.scrollSelectedIntoView()
    if (rel && reveal?.line) deps.revealFileAt(rel, reveal.line, reveal.column)
  }

  /** Retry the operation behind the visible error. */
  async function retryPreviewErr() {
    const err = deps.previewErr.value
    if (!err) return
    deps.previewErr.value = null
    const rel = err.rel ?? ''
    if (!rel) {
      await deps.reloadAll()
      return
    }
    const next = { ...deps.childCache.value }
    delete next[rel]
    deps.childCache.value = next
    try {
      await deps.ensureChildren(rel)
    } catch (e) {
      deps.previewErr.value = withWorkspaceErrorRel(e, rel)
    }
  }

  function close() {
    deps.emitClose()
  }

  function onRecentSelect(path: string) {
    deps.recentDropdownOpen.value = false
    void openFromTerminal(path)
  }

  function onEditorSaveKeydown(e: KeyboardEvent) {
    if (deps.hasContextMenu() && e.key === 'Escape') {
      e.preventDefault()
      deps.closeContextMenu()
      return
    }
  }

  function onCloseContextScroll() {
    if (deps.hasContextMenu()) deps.closeContextMenu()
  }

  function isInternalTreeMove(ev: DragEvent): boolean {
    const types = ev.dataTransfer?.types
    if (!types) return false
    return types.includes
      ? types.includes('application/x-tree-move')
      : (types as any).contains('application/x-tree-move')
  }

  function onWorkspaceDragEnter(ev: DragEvent) {
    if (isInternalTreeMove(ev)) return
    deps.markWorkspaceDragEnter()
  }

  function onWorkspaceDrop(ev: DragEvent) {
    if (isInternalTreeMove(ev)) return
    deps.markWorkspaceDrop(ev)
  }

  function onSwipeAction(payload: { rel: string; action: string }) {
    const { rel, action } = payload
    const absPath = deps.ops.absolutePath(rel)
    if (action === 'copy-path') {
      void copyToClipboard(absPath)
    } else if (action === 'insert-to-terminal') {
      window.dispatchEvent(
        new CustomEvent('terminal-insert-path', {
          detail: { path: absPath },
        })
      )
    }
  }

  function bumpTreePointerTs() {
    deps.lastTreePointerTs.value = Date.now()
  }

  function tryOpenFilePinned(rel: string) {
    deps.selectFilePinned(rel)
  }

  function getCurrentPath(): string {
    if (!deps.cwdLabel.value) return ''
    return deps.ops.absolutePath(deps.selectedRel.value ?? '')
  }

  function focus() {
    deps.rootEl.value?.focus()
  }

  function onWindowResize() {
    deps.layout.onResize()
    deps.layout.clampTreePaneWidth(deps.bodyRef.value)
  }

  function registerNavigator() {
    if (!deps.apiPaneId.value) return
    registerWorkspaceNavigator({
      paneId: deps.apiPaneId.value,
      openFile: async (rel, line, column) => {
        await deps.onSearchOpenFile(rel, line)
        deps.revealFileAt(rel, line, column)
      },
    })
  }

  watch(
    () => deps.paneId.value,
    (_newId, oldId) => {
      if (oldId) saveStateFor(oldId)
    },
    { flush: 'sync' }
  )

  watch(
    () => [deps.visible.value, deps.paneId.value, deps.inLeaf.value],
    async () => {
      if (!deps.visible.value || !deps.paneId.value) return
      await deps.boot()
      // Boot restores editor/tree state but deliberately ignores leftView.
      deps.restoreLeftView()
      // A freshly inserted files pane only carries its path; consume the
      // line/column stashed by the terminal link click after boot opened it.
      const pending = deps.takePendingFileReveal(deps.paneId.value)
      if (pending) await openFromTerminal(pending.path, pending)
    },
    { immediate: true }
  )

  watch(deps.apiPaneId, (paneId, previous) => {
    if (previous) unregisterWorkspaceNavigator(previous)
    if (paneId) registerNavigator()
  })

  onMounted(() => {
    registerNavigator()
    window.addEventListener('resize', onWindowResize)
    window.addEventListener('keydown', deps.onWorkspaceSearchKeydown)
    if (!deps.isWindow.value) {
      window.addEventListener('keydown', onEditorSaveKeydown, true)
      window.addEventListener('scroll', onCloseContextScroll, true)
      deps.ops.setActiveWorkspace()
      deps.setEditorSplitForCursorGroup(deps.editorSplit)
    }
    void deps.getApiBase()
  })

  onBeforeUnmount(() => {
    if (deps.apiPaneId.value) unregisterWorkspaceNavigator(deps.apiPaneId.value)
    if (deps.paneId.value) saveStateFor(deps.paneId.value)
    window.removeEventListener('resize', onWindowResize)
    window.removeEventListener('keydown', deps.onWorkspaceSearchKeydown)
    if (!deps.isWindow.value) {
      window.removeEventListener('keydown', onEditorSaveKeydown, true)
      window.removeEventListener('scroll', onCloseContextScroll, true)
      deps.ops.teardownWorkspaceDragDrop()
      deps.ops.clearActiveWorkspace()
      deps.setEditorSplitForCursorGroup(null)
      deps.setActiveLeaf(null)
    }
    deps.disconnectTreeWatch()
  })

  return {
    openFromTerminal,
    retryPreviewErr,
    saveStateFor,
    close,
    onRecentSelect,
    onEditorSaveKeydown,
    onCloseContextScroll,
    onWorkspaceDragEnter,
    onWorkspaceDrop,
    onSwipeAction,
    bumpTreePointerTs,
    tryOpenFilePinned,
    getCurrentPath,
    focus,
  }
}
