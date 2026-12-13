import { afterEach, describe, expect, it, vi } from 'vitest'
import * as monaco from 'monaco-editor'

/**
 * `installTransportPatches` works around what monaco-editor's LSP client
 * assumes about URIs: it lowercases them, never percent-encodes them, and
 * synchronises every model. The patches touch the transport's private send and
 * dispatch members, so a monaco upgrade can break them. This test runs them
 * against the real `WebSocketTransport` and real `monaco.Uri` values of the
 * installed monaco-editor, with models open the way the editor opens them.
 */

vi.mock('../composables/app/useTransport', () => ({ isTauri: () => false, tauriInvoke: vi.fn() }))
vi.mock('../composables/remote/activeServer', () => ({
  activeServerId: () => 'local',
  isLocalActive: () => true,
  LOCAL_SERVER_ID: 'local',
  relayPrefix: () => '',
}))
vi.mock('../composables/shared/apiBase', () => ({
  apiUrl: (path: string) => path,
  authFetch: vi.fn(),
  getApiBase: async () => '',
  wsUrl: (path: string) => path,
}))

import { installTransportPatches } from '../lsp/client'

const opened: monaco.editor.ITextModel[] = []

/** A model open on `path`, the way the editor registers it. */
function openModel(path: string, language: string): monaco.editor.ITextModel {
  const uri = monaco.Uri.file(path)
  const model = monaco.editor.getModel(uri) ?? monaco.editor.createModel('', language, uri)
  monaco.editor.setModelLanguage(model, language)
  opened.push(model)
  return model
}

interface Installed {
  /** Every message the transport handed to the socket, decoded. */
  sent: Array<{ method?: string; params?: { textDocument?: { uri?: string } } }>
  send: (message: unknown) => Promise<void>
  /** Delivers a message from the server, as the socket would. */
  deliver: (message: unknown) => Promise<void>
  /** What reached the client as an incoming message, after the patch. */
  received: unknown[]
}

function install(language: string): Installed {
  const sent: Installed['sent'] = []
  const socket = {
    // The upstream transport resolves its send promise from this callback.
    send: vi.fn((text: string, callback?: (error?: Error) => void) => {
      sent.push(JSON.parse(text))
      callback?.()
    }),
    close: vi.fn(),
    onmessage: null,
    onclose: null,
  }
  const transport = monaco.lsp.WebSocketTransport.fromWebSocket(socket as unknown as WebSocket)
  const received: unknown[] = []
  transport.setListener((message: unknown) => received.push(message))
  installTransportPatches(transport, 'pane-1', language)
  const privateMembers = transport as unknown as {
    _dispatchReceivedMessage: (message: unknown) => void
  }
  return {
    sent,
    send: (message) => transport.send(message as never),
    deliver: async (message) => {
      privateMembers._dispatchReceivedMessage(message)
      // The patch forwards through a promise chain before the client hears it.
      await Promise.resolve()
    },
    received,
  }
}

/** What the upstream client sends when the document of `model` changes. */
function didChange(model: monaco.editor.ITextModel): unknown {
  return {
    jsonrpc: '2.0',
    method: 'textDocument/didChange',
    params: {
      // The synchroniser lowercases `uri.toString(true)`: the characters are
      // kept and the case is gone.
      textDocument: { uri: model.uri.toString(true).toLowerCase(), version: 2 },
      contentChanges: [],
    },
  }
}

afterEach(() => {
  for (const model of opened.splice(0)) {
    if (!model.isDisposed()) model.dispose()
  }
})

describe('installTransportPatches, against monaco-editor as installed', () => {
  it('sends the model URI, encoded, instead of the lowercased one', async () => {
    const { send, sent } = install('rust')
    const model = openModel('/tmp/a b/café/main.rs', 'rust')

    // Upstream would send `toString(true).toLowerCase()`; the server gets the
    // model's URI, which is also what a navigation result names.
    await send(didChange(model))

    expect(sent).toHaveLength(1)
    expect(sent[0].params?.textDocument?.uri).toBe(model.uri.toString())
  })

  it('drops document sync for a language the session does not serve', async () => {
    const { send, sent } = install('rust')
    const markdown = openModel('/tmp/notes.md', 'markdown')
    const rust = openModel('/tmp/main.rs', 'rust')

    await send(didChange(markdown))
    await send(didChange(rust))

    expect(sent.map((message) => message.params?.textDocument?.uri)).toEqual([
      'file:///tmp/main.rs',
    ])
  })

  it('hands the client the spelling it keys its models by', async () => {
    const { deliver, received } = install('rust')
    // Upstream keys its model map by the lowercased, unescaped URI.
    const key = monaco.Uri.file('/tmp/a b/café/main.rs').toString(true).toLowerCase()
    await deliver({
      jsonrpc: '2.0',
      method: 'textDocument/publishDiagnostics',
      params: { uri: key, diagnostics: [] },
    })

    expect(received).toHaveLength(1)
    expect((received[0] as { params: { uri: string } }).params.uri).toBe(key)
  })

  it('answers a navigation request with the encoded URI the models use', async () => {
    const { send, sent, deliver } = install('rust')
    const model = openModel('/tmp/a b/café/main.rs', 'rust')
    const encoded = model.uri.toString()

    await send({
      jsonrpc: '2.0',
      id: 7,
      method: 'textDocument/definition',
      params: {
        textDocument: { uri: model.uri.toString(true) },
        position: { line: 0, character: 0 },
      },
    })
    await deliver({
      jsonrpc: '2.0',
      id: 7,
      result: [
        {
          uri: encoded,
          range: { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } },
        },
      ],
    })

    expect(sent[0].params?.textDocument?.uri).toBe(encoded)
  })
})
