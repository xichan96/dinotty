<template>
  <div ref="containerRef" class="monaco-editor-wrap"></div>
</template>

<script setup lang="ts">
import { ref, onMounted, onBeforeUnmount, watch } from 'vue'
import * as monaco from 'monaco-editor'
import { onThemeChange } from '../../composables/settings/useSettings'
import { registerLanguageCompletions } from './languageCompletions'
import { initBuiltInDiagnostics } from './languageDiagnostics'
import { useSyntaxCheck } from './useSyntaxCheck'
import {
  applyGitDecorations,
  clearGitDecorations,
  fetchGitDiff,
  stageLines,
  revertLines,
  createDiffWidget,
  findChangeAtLine,
  type GitChange,
  type GitDiffData,
} from './gitDecorations'
import {
  registerEditor,
  unregisterEditor,
  registerEditorContext,
  unregisterEditorContext,
} from '../../composables/workspace/useEditorRegistry'
import { acquireModel, releaseModel } from '../../lsp/modelRegistry'
import { ensureLsp } from '../../lsp/client'
import { ensureEditorOpener } from '../../lsp/editorOpener'

const props = withDefaults(
  defineProps<{
    modelValue: string
    language?: string
    readonly?: boolean
    filePath?: string
    /** Canonical `file://` URI supplied by `/api/workspace/meta`. */
    fileUri?: string
    paneId?: string
    leafId?: string
    /** Clean tab: trust the shared model instead of its own (possibly stale) buffer prop. */
    preferModelContent?: boolean
  }>(),
  { language: 'plaintext', readonly: false, fileUri: undefined, preferModelContent: false }
)

const emit = defineEmits<{
  'update:modelValue': [value: string]
  save: []
  'selection-change': [payload: { text: string; rect: DOMRect | null }]
}>()

const containerRef = ref<HTMLElement | null>(null)
let editor: monaco.editor.IStandaloneCodeEditor | null = null
let ignoreChange = false
let gitDecorationIds: string[] = []
let gitDiffData: GitDiffData | null = null
let activeDiffWidget: { dispose: () => void } | null = null
let scheduleCheck: (
  paneId: string | undefined,
  filePath: string | undefined,
  language: string
) => void = () => {}
let disposeSyntaxCheck: () => void = () => {}
let lastSelectionText = ''
let currentUri: monaco.Uri | null = null
let anonymousModel: monaco.editor.ITextModel | null = null
let editorContextRegistered = false

function parseUri(value: string | undefined): monaco.Uri | null {
  if (!value) return null
  try {
    return monaco.Uri.parse(value)
  } catch {
    return null
  }
}

function getTheme(): string {
  const root = document.documentElement
  const bg = getComputedStyle(root).getPropertyValue('--bg').trim()
  if (!bg) return 'vs-dark'
  const r = parseInt(bg.slice(1, 3), 16) || 0
  const g = parseInt(bg.slice(3, 5), 16) || 0
  const b = parseInt(bg.slice(5, 7), 16) || 0
  return (r + g + b) / 3 < 128 ? 'vs-dark' : 'vs'
}

onMounted(() => {
  if (!containerRef.value) return

  const initialUri = parseUri(props.fileUri)
  const model = initialUri ? acquireModel(initialUri, props.language, props.modelValue) : null
  currentUri = model?.uri ?? null
  if (model && model.getValue() !== props.modelValue) {
    if (props.preferModelContent) {
      emit('update:modelValue', model.getValue())
    } else {
      model.setValue(props.modelValue)
    }
  }

  const options: monaco.editor.IStandaloneEditorConstructionOptions = {
    theme: getTheme(),
    readOnly: props.readonly,
    minimap: { enabled: true },
    glyphMargin: false,
    scrollBeyondLastLine: false,
    automaticLayout: true,
    fontSize: 13,
    lineNumbers: 'on',
    wordWrap: 'on',
    quickSuggestions: true,
    suggestOnTriggerCharacters: true,
    tabSize: 2,
    renderWhitespace: 'selection',
    overviewRulerLanes: 3,
    hideCursorInOverviewRuler: true,
    scrollbar: { verticalScrollbarSize: 10, horizontalScrollbarSize: 10 },
  }
  if (model) {
    options.model = model
  } else {
    options.value = props.modelValue
    options.language = props.language
  }
  editor = monaco.editor.create(containerRef.value, options)
  if (!model) anonymousModel = editor.getModel()

  editor.onDidChangeModelContent(() => {
    if (ignoreChange) return
    const val = editor!.getValue()
    emit('update:modelValue', val)
    scheduleCheck(props.paneId, props.filePath, props.language)
  })

  if (props.leafId) {
    registerEditor(props.leafId, editor)
  }
  if (props.leafId && props.paneId) {
    registerEditorContext(editor, { paneId: props.paneId, leafId: props.leafId })
    editorContextRegistered = true
  }
  ensureEditorOpener()
  // Only file-backed models get LSP: anonymous preview models have no URI
  // the bridge can validate, and would otherwise spawn a server for nothing.
  if (model) void ensureLsp(props.paneId, props.language)

  registerLanguageCompletions(props.language)

  initBuiltInDiagnostics()
  const syntaxCheck = useSyntaxCheck(editor)
  scheduleCheck = syntaxCheck.scheduleCheck
  disposeSyntaxCheck = syntaxCheck.dispose

  editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS, () => {
    emit('save')
  })

  editor.onMouseDown((e) => {
    if (
      (e.target.type === monaco.editor.MouseTargetType.GUTTER_GLYPH_MARGIN ||
        e.target.type === monaco.editor.MouseTargetType.GUTTER_LINE_DECORATIONS) &&
      gitDiffData?.changes.length &&
      e.target.position
    ) {
      const line = e.target.position.lineNumber
      const change = findChangeAtLine(gitDiffData.changes, line)
      if (change) openDiffWidget(change)
    }
  })

  editor.onDidChangeCursorSelection((e) => {
    const sel = e.selection
    if (!sel.isEmpty()) {
      const model = editor!.getModel()
      if (!model) {
        if (lastSelectionText) {
          lastSelectionText = ''
          emit('selection-change', { text: '', rect: null })
        }
        return
      }
      const text = model.getValueInRange(sel)
      if (!text) {
        if (lastSelectionText) {
          lastSelectionText = ''
          emit('selection-change', { text: '', rect: null })
        }
        return
      }
      if (text === lastSelectionText) return
      lastSelectionText = text
      const endLine = sel.endLineNumber
      const endCol = sel.endColumn
      const visiblePos = editor!.getScrolledVisiblePosition({ lineNumber: endLine, column: endCol })
      if (!visiblePos) {
        emit('selection-change', { text, rect: null })
        return
      }
      const editorDom = editor!.getDomNode()
      if (!editorDom) {
        emit('selection-change', { text, rect: null })
        return
      }
      const editorRect = editorDom.getBoundingClientRect()
      const x = editorRect.left + visiblePos.left
      const y = editorRect.top + visiblePos.top + visiblePos.height
      emit('selection-change', { text, rect: new DOMRect(x, y, 0, 0) })
    } else {
      if (lastSelectionText) {
        lastSelectionText = ''
        emit('selection-change', { text: '', rect: null })
      }
    }
  })

  loadGitDecorations()
})

const unsubTheme = onThemeChange(() => {
  if (editor) {
    monaco.editor.setTheme(getTheme())
  }
})

async function loadGitDecorations() {
  if (!editor || !props.filePath || !props.paneId) return
  clearGitDecorations(editor, gitDecorationIds)
  gitDecorationIds = []
  gitDiffData = null
  const data = await fetchGitDiff(props.paneId, props.filePath)
  if (!data || !data.isGitRepo || !editor) return
  gitDiffData = data
  gitDecorationIds = applyGitDecorations(editor, data.changes)
}

function closeDiffWidget() {
  if (activeDiffWidget) {
    activeDiffWidget.dispose()
    activeDiffWidget = null
  }
}

function openDiffWidget(change: GitChange) {
  if (!editor || !gitDiffData?.originalContent) return
  closeDiffWidget()
  activeDiffWidget = createDiffWidget(
    editor,
    change,
    gitDiffData.originalContent,
    gitDiffData.changes,
    {
      onStage: async (c) => {
        if (!props.paneId || !props.filePath) return
        const ok = await stageLines(props.paneId, props.filePath, c.modifiedStart, c.modifiedEnd)
        if (ok) {
          closeDiffWidget()
          await loadGitDecorations()
        }
      },
      onRevert: async (c) => {
        if (!props.paneId || !props.filePath || !gitDiffData?.originalContent) return
        const origLines = gitDiffData.originalContent.split('\n')
        const start = (c.originalStart ?? 1) - 1
        const end = c.originalEnd ?? start
        const lines = origLines.slice(start, end).join('\n')
        const ok = await revertLines(
          props.paneId,
          props.filePath,
          c.modifiedStart,
          c.modifiedEnd,
          lines
        )
        if (ok) {
          closeDiffWidget()
          emit('save')
        }
      },
      onClose: closeDiffWidget,
      onNavigate: (c) => openDiffWidget(c),
    }
  )
}

onBeforeUnmount(() => {
  disposeSyntaxCheck()
  closeDiffWidget()
  unsubTheme()
  if (props.leafId) {
    unregisterEditor(props.leafId)
  }
  if (editor) {
    if (editorContextRegistered) unregisterEditorContext(editor)
    editor.setModel(null)
    editor.dispose()
  }
  editor = null
  editorContextRegistered = false
  if (currentUri) {
    releaseModel(currentUri)
    currentUri = null
  }
  anonymousModel?.dispose()
  anonymousModel = null
})

function switchModel(uri: monaco.Uri | null, language: string, value: string): void {
  if (!editor) return
  const previousUri = currentUri
  const previousAnonymous = anonymousModel
  anonymousModel = null

  let next: monaco.editor.ITextModel
  if (uri) {
    next = acquireModel(uri, language, value)
    currentUri = uri
  } else {
    currentUri = null
    next = monaco.editor.createModel(value, language)
    anonymousModel = next
  }

  editor.setModel(next)
  if (uri) {
    monaco.editor.setModelLanguage(next, language)
    if (props.preferModelContent) {
      if (next.getValue() !== value) emit('update:modelValue', next.getValue())
    } else if (next.getValue() !== value) {
      ignoreChange = true
      next.setValue(value)
      ignoreChange = false
    }
  }

  if (previousUri) releaseModel(previousUri)
  previousAnonymous?.dispose()
}

watch(
  () => [props.fileUri, props.filePath, props.modelValue, props.language] as const,
  (
    [fileUri, filePath, value, language],
    [previousUri, previousPath, previousValue, previousLanguage]
  ) => {
    if (!editor) return
    const uri = parseUri(fileUri)
    const previous = parseUri(previousUri)
    const languageChanged = language !== previousLanguage
    // Registered once per language, whichever way the language is reached. A
    // new file brings its language with it, and these are the only completions
    // when no language server answers.
    if (languageChanged) registerLanguageCompletions(language)
    if ((uri?.toString() ?? '') !== (previous?.toString() ?? '')) {
      switchModel(uri, language, value)
    } else {
      if (languageChanged) {
        const model = editor.getModel()
        if (model) monaco.editor.setModelLanguage(model, language)
      }
      if (value !== previousValue) {
        const model = editor.getModel()
        if (model && model.getValue() !== value) {
          ignoreChange = true
          model.setValue(value)
          ignoreChange = false
        }
      }
    }
    if (filePath !== previousPath) {
      closeDiffWidget()
      loadGitDecorations()
    }
    if (fileUri) void ensureLsp(props.paneId, language)
    scheduleCheck(props.paneId, props.filePath, props.language)
  }
)

watch(
  () => props.readonly,
  (ro) => {
    editor?.updateOptions({ readOnly: ro })
  }
)

defineExpose({
  refreshGitDecorations: loadGitDecorations,
  getEditor: () => editor,
})
</script>

<style scoped>
.monaco-editor-wrap {
  flex: 1 1 0;
  min-height: 0;
  min-width: 0;
  overflow: hidden;
}
</style>
