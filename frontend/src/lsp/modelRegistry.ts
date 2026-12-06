import * as monaco from 'monaco-editor'

/**
 * Monaco models with a real `file://` identity.
 *
 * `MonacoEditor` used to create an anonymous model per mount and never
 * dispose it. LSP needs stable file URIs (definitions, peek, document sync),
 * so models are now created from the server-provided URI and shared between
 * editor leaves. Models used by a mounted editor are pinned; the rest are
 * evicted LRU.
 */

interface Entry {
  uri: monaco.Uri
  model: monaco.editor.ITextModel
  refs: number
  used: number
}

const entries = new Map<string, Entry>()
const MAX_MODELS = 32
const MAX_CHARS = 4 * 1024 * 1024
let clock = 0

function key(uri: monaco.Uri): string {
  return uri.toString()
}

function touch(entry: Entry): void {
  entry.used = ++clock
}

function totalChars(): number {
  let total = 0
  for (const entry of entries.values()) {
    total += entry.model.isDisposed() ? 0 : entry.model.getValueLength()
  }
  return total
}

function evict(): void {
  if (entries.size <= MAX_MODELS && totalChars() <= MAX_CHARS) return
  const candidates = [...entries.values()]
    .filter((entry) => entry.refs === 0)
    .sort((a, b) => a.used - b.used)
  for (const entry of candidates) {
    if (entries.size <= MAX_MODELS && totalChars() <= MAX_CHARS) break
    entries.delete(key(entry.uri))
    if (!entry.model.isDisposed()) entry.model.dispose()
  }
}

function create(uri: monaco.Uri, language: string, text: string): monaco.editor.ITextModel {
  const existing = monaco.editor.getModel(uri)
  const model = existing ?? monaco.editor.createModel(text, language, uri)
  if (existing && model.getLanguageId() !== language) {
    monaco.editor.setModelLanguage(model, language)
  }
  return model
}

/** Model held by a mounted editor. The caller must eventually release it. */
export function acquireModel(
  uri: monaco.Uri,
  language: string,
  text: string
): monaco.editor.ITextModel {
  const entryKey = key(uri)
  let entry = entries.get(entryKey)
  if (!entry || entry.model.isDisposed()) {
    const model = create(uri, language, text)
    entry = { uri: model.uri, model, refs: 0, used: 0 }
    entries.set(entryKey, entry)
  } else if (entry.model.getLanguageId() !== language) {
    monaco.editor.setModelLanguage(entry.model, language)
  }
  entry.refs += 1
  touch(entry)
  return entry.model
}

export function releaseModel(uri: monaco.Uri): void {
  const entry = entries.get(key(uri))
  if (!entry) return
  entry.refs = Math.max(0, entry.refs - 1)
  touch(entry)
  evict()
}

/**
 * Create or reuse a model without pinning it (peek targets). The LRU owns it
 * from here on.
 */
export function ensureModel(
  uri: monaco.Uri,
  language: string,
  text: string
): monaco.editor.ITextModel {
  const entryKey = key(uri)
  const entry = entries.get(entryKey)
  if (entry && !entry.model.isDisposed()) {
    if (entry.model.getLanguageId() !== language) {
      monaco.editor.setModelLanguage(entry.model, language)
    }
    touch(entry)
    return entry.model
  }
  const model = create(uri, language, text)
  entries.set(entryKey, { uri: model.uri, model, refs: 0, used: ++clock })
  evict()
  return model
}

export function modelForUri(uri: monaco.Uri): monaco.editor.ITextModel | null {
  const entry = entries.get(key(uri))
  return entry && !entry.model.isDisposed() ? entry.model : null
}

/** Test helper: drop every tracked model. */
export function disposeAllModels(): void {
  for (const entry of entries.values()) {
    if (!entry.model.isDisposed()) entry.model.dispose()
  }
  entries.clear()
}
