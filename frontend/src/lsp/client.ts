import * as monaco from 'monaco-editor'
import { apiUrl, authFetch, getApiBase, wsUrl } from '../composables/shared/apiBase'
import { ensureModel } from './modelRegistry'

const SUPPORTED = new Set(['rust', 'typescript', 'javascript', 'python', 'go'])
const NAVIGATION_METHODS = new Set([
  'textDocument/definition',
  'textDocument/declaration',
  'textDocument/typeDefinition',
  'textDocument/implementation',
  'textDocument/references',
])
const MAX_PEEK_MODELS = 30
const MAX_PEEK_CHARS = 4 * 1024 * 1024

interface LspSession {
  language: string
  paneId: string
  socket: WebSocket
  client: monaco.lsp.MonacoLspClient
  dead: boolean
}

const sessions = new Map<string, LspSession>()
const pending = new Map<string, Promise<void>>()
const retryAfter = new Map<string, number>()

/**
 * Connect the built-in Monaco LSP client for one language. Sessions are
 * language-scoped because Monaco registers providers per language globally.
 * The first pane/root for a language wins; a second root is intentionally not
 * connected (the backend would expose the same `(root, language)` pair, and
 * two clients would merge each other's results).
 */
export function ensureLsp(paneId: string | undefined, language: string | undefined): Promise<void> {
  if (import.meta.env.MODE === 'test') return Promise.resolve()
  if (!paneId || !language || !SUPPORTED.has(language)) return Promise.resolve()
  // TypeScript and JavaScript share one vtsls process. Key both by the
  // canonical language so a TS and a JS editor never spawn two servers.
  const key = sessionKey(language)
  if (sessions.has(key)) return Promise.resolve()
  if ((retryAfter.get(key) ?? 0) > Date.now()) return Promise.resolve()
  const inFlight = pending.get(key)
  if (inFlight) return inFlight

  const promise = connect(paneId, key).finally(() => pending.delete(key))
  pending.set(key, promise)
  return promise
}

function sessionKey(language: string): string {
  return language === 'javascript' ? 'typescript' : language
}

async function connect(paneId: string, language: string): Promise<void> {
  try {
    await getApiBase()
    const socket = await openSocket(
      wsUrl(
        `/api/workspace/lsp/ws?pane_id=${encodeURIComponent(paneId)}&language=${encodeURIComponent(language)}`
      )
    )
    const transport = monaco.lsp.WebSocketTransport.fromWebSocket(socket)
    installTransportPatches(transport, paneId, language)
    const client = new monaco.lsp.MonacoLspClient(transport)
    // The upstream client has no dispose() and leaks provider registrations;
    // keep the dead session so we never register a second set for this language.
    void (client as unknown as { _initPromise?: Promise<void> })._initPromise
      ?.then(() => {
        console.info('[lsp] ready', language)
      })
      .catch((error) => {
        console.warn('[lsp] initialize failed', language, error)
      })
    retryAfter.delete(language)
    const session: LspSession = { language, paneId, socket, client, dead: false }
    sessions.set(language, session)
    socket.addEventListener('close', () => {
      session.dead = true
      console.warn('[lsp] disconnected', language)
    })
  } catch (error) {
    retryAfter.set(language, Date.now() + 30_000)
    console.warn('[lsp] connect failed', language, error)
  }
}

function openSocket(url: string): Promise<WebSocket> {
  return new Promise((resolve, reject) => {
    const socket = new WebSocket(url)
    const cleanup = () => {
      socket.removeEventListener('open', onOpen)
      socket.removeEventListener('error', onError)
      socket.removeEventListener('close', onClose)
    }
    const onOpen = () => {
      cleanup()
      resolve(socket)
    }
    const onError = () => {
      cleanup()
      reject(new Error('lsp websocket failed'))
    }
    const onClose = () => {
      cleanup()
      reject(new Error('lsp websocket closed'))
    }
    socket.addEventListener('open', onOpen)
    socket.addEventListener('error', onError)
    socket.addEventListener('close', onClose)
  })
}

/**
 * `MonacoLspClient` lowercases every URI it sees (upstream assumption of a
 * case-insensitive filesystem) and uses `toString(true)` without percent
 * encoding. That breaks Linux paths with uppercase letters and any path with
 * spaces/non-ASCII. Rewrite around it:
 *   - outgoing → the model's encoded URI, so the server receives the real path
 *   - navigation responses → encoded, so they equal the model URIs
 *   - hover/diagnostics → raw, because the client keys its reverse model map
 *     by the lowercased raw URI
 */
/** Exported so a test can run the patches against the real transport. */
export function installTransportPatches(
  transport: monaco.lsp.WebSocketTransport,
  paneId: string,
  sessionLanguage: string
): void {
  const toRaw = new Map<string, string>()
  const toEncoded = new Map<string, string>()
  const languageByUri = new Map<string, string>()
  const requestMethods = new Map<string, string>()

  const add = (model: monaco.editor.ITextModel) => {
    const raw = model.uri.toString(true)
    const encoded = model.uri.toString()
    toRaw.set(raw.toLowerCase(), raw)
    toRaw.set(encoded.toLowerCase(), raw)
    toEncoded.set(raw.toLowerCase(), encoded)
    toEncoded.set(encoded.toLowerCase(), encoded)
    languageByUri.set(raw.toLowerCase(), model.getLanguageId())
    languageByUri.set(encoded.toLowerCase(), model.getLanguageId())
    model.onDidChangeLanguage(() => {
      languageByUri.set(raw.toLowerCase(), model.getLanguageId())
      languageByUri.set(encoded.toLowerCase(), model.getLanguageId())
    })
  }
  const remove = (model: monaco.editor.ITextModel) => {
    const raw = model.uri.toString(true).toLowerCase()
    const encoded = model.uri.toString().toLowerCase()
    toRaw.delete(raw)
    toRaw.delete(encoded)
    toEncoded.delete(raw)
    toEncoded.delete(encoded)
    languageByUri.delete(raw)
    languageByUri.delete(encoded)
  }

  for (const model of monaco.editor.getModels()) add(model)
  monaco.editor.onDidCreateModel(add)
  monaco.editor.onWillDisposeModel(remove)

  const patchable = transport as unknown as {
    _sendImpl: (message: unknown) => Promise<void>
    _dispatchReceivedMessage: (message: unknown) => void
  }
  const originalSend = patchable._sendImpl.bind(patchable)
  patchable._sendImpl = (message) => {
    // The upstream synchronizer opens every model, regardless of the
    // server's document selector. Drop documents for other languages.
    if (isWrongLanguageSync(message, sessionLanguage, languageByUri)) {
      return Promise.resolve()
    }
    trackRequest(message, requestMethods)
    return originalSend(rewrite(message, toEncoded))
  }

  const originalDispatch = patchable._dispatchReceivedMessage.bind(patchable)
  patchable._dispatchReceivedMessage = (message) => {
    // Decide before precreatePeekModels consumes the request-method entry.
    const raw = wantsRawUris(message, requestMethods)
    void precreatePeekModels(message, paneId, requestMethods).finally(() => {
      originalDispatch(rewrite(message, raw ? toRaw : toEncoded))
    })
  }
}

function wantsRawUris(message: unknown, requestMethods: Map<string, string>): boolean {
  if (!message || typeof message !== 'object') return false
  const value = message as { id?: unknown; method?: unknown }
  if (value.method === 'textDocument/publishDiagnostics') return true
  if (value.id === undefined) return false
  const requestMethod = requestMethods.get(String(value.id))
  if (!requestMethod) return false
  return !NAVIGATION_METHODS.has(requestMethod)
}

const DOCUMENT_SYNC_METHODS = new Set([
  'textDocument/didOpen',
  'textDocument/didChange',
  'textDocument/didClose',
])

function isWrongLanguageSync(
  message: unknown,
  sessionLanguage: string,
  languageByUri: Map<string, string>
): boolean {
  if (!message || typeof message !== 'object') return false
  const value = message as {
    method?: unknown
    params?: { textDocument?: { uri?: unknown } }
  }
  if (typeof value.method !== 'string' || !DOCUMENT_SYNC_METHODS.has(value.method)) return false
  const uri = value.params?.textDocument?.uri
  if (typeof uri !== 'string') return false
  const modelLanguage = languageByUri.get(uri.toLowerCase())
  if (!modelLanguage) return false
  return !languageMatches(modelLanguage, sessionLanguage)
}

function languageMatches(modelLanguage: string, sessionLanguage: string): boolean {
  if (sessionLanguage === 'typescript' || sessionLanguage === 'javascript') {
    return modelLanguage === 'typescript' || modelLanguage === 'javascript'
  }
  return modelLanguage === sessionLanguage
}

function trackRequest(message: unknown, methods: Map<string, string>): void {
  if (!message || typeof message !== 'object') return
  const value = message as { method?: unknown; id?: unknown }
  if (typeof value.method !== 'string' || value.id === undefined) return
  if (value.method.startsWith('textDocument/')) methods.set(String(value.id), value.method)
}

function rewrite(value: unknown, map: Map<string, string>): unknown {
  if (typeof value === 'string') {
    if (!value.startsWith('file:')) return value
    return map.get(value.toLowerCase()) ?? value
  }
  if (Array.isArray(value)) {
    for (let index = 0; index < value.length; index += 1) {
      value[index] = rewrite(value[index], map)
    }
    return value
  }
  if (value && typeof value === 'object') {
    const record = value as Record<string, unknown>
    for (const key of Object.keys(record)) record[key] = rewrite(record[key], map)
  }
  return value
}

export async function precreatePeekModels(
  message: unknown,
  paneId: string,
  methods: Map<string, string>
): Promise<void> {
  if (!message || typeof message !== 'object') return
  const value = message as { id?: unknown; method?: unknown; result?: unknown }
  if (value.id === undefined || value.method !== undefined) return
  const method = methods.get(String(value.id))
  if (!method) return
  methods.delete(String(value.id))
  if (!NAVIGATION_METHODS.has(method)) return

  const uris = new Set<string>()
  collectFileUris(value.result, uris)
  let chars = 0
  for (const uri of [...uris].slice(0, MAX_PEEK_MODELS)) {
    if (chars >= MAX_PEEK_CHARS) break
    try {
      const parsed = monaco.Uri.parse(uri)
      if (monaco.editor.getModel(parsed)) continue
      const rel = await resolveLspUri(paneId, uri)
      if (!rel) continue
      const response = await authFetch(
        apiUrl(
          `/api/workspace/meta?pane_id=${encodeURIComponent(paneId)}&path=${encodeURIComponent(rel)}`
        ),
        { signal: AbortSignal.timeout(8000) }
      )
      if (!response.ok) continue
      const meta = (await response.json()) as {
        content?: string
        uri?: string
        language?: string
        truncated?: boolean
      }
      if (meta.truncated) continue
      if (!meta.content || !meta.uri || !meta.uri.startsWith('file:')) continue
      if (chars + meta.content.length > MAX_PEEK_CHARS) continue
      ensureModel(monaco.Uri.parse(meta.uri), meta.language ?? 'plaintext', meta.content)
      chars += meta.content.length
    } catch {
      // Ignore malformed/virtual URIs; the location is still returned.
    }
  }
}

function collectFileUris(value: unknown, out: Set<string>): void {
  if (typeof value === 'string') {
    if (value.startsWith('file:')) out.add(value)
    return
  }
  if (Array.isArray(value)) {
    for (const item of value) collectFileUris(item, out)
    return
  }
  if (value && typeof value === 'object') {
    for (const item of Object.values(value)) collectFileUris(item, out)
  }
}

/** Map a definition target back to a workspace-relative path, server-side. */
export async function resolveLspUri(paneId: string, uri: string): Promise<string | null> {
  try {
    const response = await authFetch(
      apiUrl(
        `/api/workspace/lsp/resolve?pane_id=${encodeURIComponent(paneId)}&uri=${encodeURIComponent(uri)}`
      ),
      { signal: AbortSignal.timeout(8000) }
    )
    if (!response.ok) return null
    const data = (await response.json()) as { path?: string }
    return typeof data.path === 'string' ? data.path : null
  } catch {
    return null
  }
}

/** Test/teardown helper. */
export function closeLsp(language: string): void {
  const key = sessionKey(language)
  const session = sessions.get(key)
  if (!session) return
  sessions.delete(key)
  session.socket.close()
}
