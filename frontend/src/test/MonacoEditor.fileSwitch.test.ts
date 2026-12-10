import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { nextTick } from 'vue'

/**
 * `MonacoEditor` keeps one model per file URI and merges the file / text /
 * language props into a single watcher. These tests pin what that watcher
 * must still do when the file changes: hand the editor the new file's model,
 * and register the built-in completions for the new file's language. The
 * second one is easy to lose, because the completions used to be registered
 * by a watcher of their own.
 */

const mocks = vi.hoisted(() => {
  interface FakeModel {
    uri: { toString(): string }
    language: string
    value: string
    disposed: boolean
    getValue(): string
    getValueLength(): number
    getLanguageId(): string
    setValue(next: string): void
    isDisposed(): boolean
    dispose(): void
  }

  interface FakeEditor {
    model: FakeModel | null
    onDidChangeModelContent: () => { dispose(): void }
    onMouseDown: () => { dispose(): void }
    onDidChangeCursorSelection: () => { dispose(): void }
    addCommand: ReturnType<typeof vi.fn>
    getModel(): FakeModel | null
    setModel(next: FakeModel | null): void
    getValue(): string
    updateOptions: ReturnType<typeof vi.fn>
    getScrolledVisiblePosition(): null
    getDomNode(): null
    dispose: ReturnType<typeof vi.fn>
  }

  const models = new Map<string, FakeModel>()
  let anonymous = 0

  function makeModel(uri: { toString(): string }, language: string, value: string): FakeModel {
    const model = { uri, language, value, disposed: false } as FakeModel
    model.getValue = () => model.value
    model.getValueLength = () => model.value.length
    model.getLanguageId = () => model.language
    model.setValue = (next) => {
      model.value = next
    }
    model.isDisposed = () => model.disposed
    model.dispose = () => {
      model.disposed = true
    }
    return model
  }

  const editor = {
    createModel(value: string, language: string, uri?: { toString(): string }): FakeModel {
      const model = uri
        ? makeModel(uri, language, value)
        : makeModel({ toString: () => `model-${anonymous++}` }, language, value)
      if (uri) models.set(uri.toString(), model)
      return model
    },
    getModel: (uri: { toString(): string }) => models.get(uri.toString()) ?? null,
    setModelLanguage(model: FakeModel, language: string) {
      model.language = language
    },
    setTheme: vi.fn(),
    create(
      _container: HTMLElement,
      options: { model?: FakeModel; value?: string; language?: string }
    ): FakeEditor {
      const instance: FakeEditor = {
        model:
          options.model ?? editor.createModel(options.value ?? '', options.language ?? 'plaintext'),
        onDidChangeModelContent: () => ({ dispose() {} }),
        onMouseDown: () => ({ dispose() {} }),
        onDidChangeCursorSelection: () => ({ dispose() {} }),
        addCommand: vi.fn(),
        getModel: () => instance.model,
        setModel: (next) => {
          instance.model = next
        },
        getValue: () => instance.model?.getValue() ?? '',
        updateOptions: vi.fn(),
        getScrolledVisiblePosition: () => null,
        getDomNode: () => null,
        dispose: vi.fn(),
      }
      return instance
    },
  }

  return {
    editor,
    models,
    registerLanguageCompletions: vi.fn(),
    ensureLsp: vi.fn(async () => undefined),
    fetchGitDiff: vi.fn(async () => null),
  }
})

vi.mock('monaco-editor', () => ({
  Uri: { parse: (value: string) => ({ toString: () => value }) },
  KeyMod: { CtrlCmd: 1 },
  KeyCode: { KeyS: 2 },
  MouseTargetType: { GUTTER_GLYPH_MARGIN: 1, GUTTER_LINE_DECORATIONS: 2 },
  editor: mocks.editor,
}))
vi.mock('../components/workspace/languageCompletions', () => ({
  registerLanguageCompletions: mocks.registerLanguageCompletions,
}))
vi.mock('../components/workspace/languageDiagnostics', () => ({
  initBuiltInDiagnostics: vi.fn(),
}))
vi.mock('../components/workspace/useSyntaxCheck', () => ({
  useSyntaxCheck: () => ({ scheduleCheck: vi.fn(), dispose: vi.fn() }),
}))
vi.mock('../components/workspace/gitDecorations', () => ({
  applyGitDecorations: vi.fn(() => []),
  clearGitDecorations: vi.fn(),
  fetchGitDiff: mocks.fetchGitDiff,
  stageLines: vi.fn(),
  revertLines: vi.fn(),
  createDiffWidget: vi.fn(),
  findChangeAtLine: vi.fn(),
}))
vi.mock('../composables/settings/useSettings', () => ({ onThemeChange: () => () => {} }))
vi.mock('../lsp/client', () => ({ ensureLsp: mocks.ensureLsp }))
vi.mock('../lsp/editorOpener', () => ({ ensureEditorOpener: vi.fn() }))

import MonacoEditor from '../components/workspace/MonacoEditor.vue'
import { disposeAllModels } from '../lsp/modelRegistry'

type Model = { uri: { toString(): string }; getValue: () => string } | null
type Editor = { getModel: () => Model }

function currentModel(wrapper: ReturnType<typeof mount>): Model {
  const exposed = wrapper.vm as unknown as { getEditor: () => Editor }
  return exposed.getEditor().getModel()
}

async function switchToFile(
  wrapper: ReturnType<typeof mount>,
  file: { uri: string; language: string; text: string }
): Promise<void> {
  await wrapper.setProps({ fileUri: file.uri, language: file.language, modelValue: file.text })
  await nextTick()
}

describe('MonacoEditor when the file changes', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mocks.models.clear()
    disposeAllModels()
  })

  afterEach(() => {
    disposeAllModels()
  })

  it('shows the new file in its own model and starts a language-server session for it', async () => {
    const wrapper = mount(MonacoEditor, {
      props: {
        modelValue: '# Notes',
        language: 'markdown',
        fileUri: 'file:///work/notes.md',
        paneId: 'pane-1',
        leafId: 'leaf-1',
      },
    })

    await switchToFile(wrapper, {
      uri: 'file:///work/main.rs',
      language: 'rust',
      text: 'fn main() {}',
    })

    const model = currentModel(wrapper)
    expect(model?.uri.toString()).toBe('file:///work/main.rs')
    expect(model?.getValue()).toBe('fn main() {}')
    expect(mocks.ensureLsp).toHaveBeenLastCalledWith('pane-1', 'rust')
    wrapper.unmount()
  })

  it('registers the built-in completions for a language first reached by switching files', async () => {
    const wrapper = mount(MonacoEditor, {
      props: {
        modelValue: '# Notes',
        language: 'markdown',
        fileUri: 'file:///work/notes.md',
        paneId: 'pane-1',
        leafId: 'leaf-1',
      },
    })
    expect(mocks.registerLanguageCompletions).toHaveBeenLastCalledWith('markdown')

    await switchToFile(wrapper, {
      uri: 'file:///work/main.rs',
      language: 'rust',
      text: 'fn main() {}',
    })

    // Built-in completions are the only completions when no language server
    // is installed, or in the detached viewer where LSP is off.
    expect(mocks.registerLanguageCompletions).toHaveBeenLastCalledWith('rust')
    wrapper.unmount()
  })
})
