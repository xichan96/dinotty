import * as monaco from 'monaco-editor'
import { getEditorContext } from '../composables/workspace/useEditorRegistry'
import { getWorkspaceNavigator } from './workspaceNavigator'
import { resolveLspUri } from './client'

let installed: monaco.IDisposable | null = null

/**
 * Install the global Monaco opener once. The built-in `monaco.lsp` client
 * produces `file://` locations; this turns them into workspace tabs. Paths
 * outside the pane root are left to a future read-only overlay.
 */
export function ensureEditorOpener(): void {
  if (installed) return
  if (typeof monaco.editor.registerEditorOpener !== 'function') return
  installed = monaco.editor.registerEditorOpener({
    async openCodeEditor(source, resource, selectionOrPosition) {
      const editor = source as monaco.editor.IStandaloneCodeEditor
      const model = editor.getModel()
      const uri = resource.toString()

      if (model && model.uri.toString() === uri) {
        setSelection(editor, selectionOrPosition)
        return true
      }

      const context = getEditorContext(editor)
      if (!context) return false
      const navigator = getWorkspaceNavigator(context.paneId)
      if (!navigator) return false

      const rel = await resolveLspUri(context.paneId, uri)
      if (!rel) {
        console.warn('[lsp] target is outside the workspace; overlay not implemented yet', uri)
        return false
      }

      const { line, column } = positionOf(selectionOrPosition)
      await navigator.openFile(rel, line, column)
      return true
    },
  })
}

function positionOf(value?: monaco.IRange | monaco.IPosition): { line: number; column: number } {
  if (!value) return { line: 1, column: 1 }
  if ('lineNumber' in value) return { line: value.lineNumber, column: value.column }
  return { line: value.startLineNumber, column: value.startColumn }
}

function setSelection(
  editor: monaco.editor.IStandaloneCodeEditor,
  value?: monaco.IRange | monaco.IPosition
): void {
  if (!value) return
  if ('lineNumber' in value) {
    editor.setPosition(value)
  } else {
    editor.setSelection(value)
  }
  editor.revealPositionInCenterIfOutsideViewport(
    'lineNumber' in value ? value : { lineNumber: value.startLineNumber, column: value.startColumn }
  )
}
