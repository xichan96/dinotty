// Built-in files/web preview launcher: split vs float vs native window,
// float content registry, docking and the window-drop listener. Extracted from
// useAppCore; plugins keep their own launcher path.
import { shallowReactive, type Ref } from 'vue'
import type { FloatWindowContent, PreviewOpenMode } from '../../types/floatWindow'
import { floatWindowId, resolvePreviewOpenMode } from '../../types/floatWindow'
import { getAllLeaves, paneKind, type LeafPane, type Tab } from '../../types/pane'
import { settings } from '../settings/useSettings'
import { isTauri, tauriInvoke } from '../app/useTransport'
import { usePreviewDockReceiver, type PreviewDockOutcome } from './usePreviewDockReceiver'
import type { PreviewDockRequest } from './previewWindowBridge'
import type { usePluginFloatWindowsStore } from '../../stores/pluginFloatWindows'

export interface PreviewOpenPayload {
  path?: string
  url?: string
}

type PreviewWindowContent = Extract<FloatWindowContent, { kind: 'files' | 'web' }>

export interface PreviewLauncherDeps {
  tabs: Ref<Tab[]>
  activeTab: Ref<Tab | null | undefined>
  activeTerminalLeaf: Ref<LeafPane | null | undefined>
  activeTerminalSourcePane: Ref<string | null | undefined>
  floatWindows: ReturnType<typeof usePluginFloatWindowsStore>
  openOrFocusPreview: (kind: 'files' | 'web', payload: PreviewOpenPayload) => void
  splitPane: {
    insertNonTerminalPane: (
      kind: 'files' | 'web',
      payload: PreviewOpenPayload,
      direction?: 'horizontal' | 'vertical',
      targetPaneId?: string
    ) => Promise<boolean>
  }
  t: (key: string) => string
  toast?: { warning: (message: string) => void }
}

export function usePreviewLauncher(deps: PreviewLauncherDeps) {
  const { tabs, activeTab, activeTerminalLeaf, activeTerminalSourcePane, floatWindows, t } = deps
  // One in-app float id per kind ('float:files' / 'float:web'); native windows
  // are multi-instance. The host layer resolves and drops content by id.
  const previewFloatContents = shallowReactive<Record<string, FloatWindowContent>>({})

  function isLiveTerminalLeaf(paneId: string): boolean {
    for (const tab of tabs.value) {
      if (tab.type !== 'terminal') continue
      for (const leaf of getAllLeaves(tab.layout)) {
        if (paneKind(leaf) === 'terminal' && leaf.paneId === paneId) return true
      }
    }
    return false
  }

  function getPreviewFloatContent(id: string): FloatWindowContent | undefined {
    const content = previewFloatContents[id]
    if (!content) return undefined
    // A files window bound to a dead terminal session is meaningless.
    if (content.kind === 'files' && !isLiveTerminalLeaf(content.sourcePaneId)) return undefined
    return content
  }

  function openPreviewFloat(content: FloatWindowContent): void {
    previewFloatContents[floatWindowId(content)] = content
    floatWindows.open(floatWindowId(content))
  }

  function previewOpenModePref(kind: 'files' | 'web'): PreviewOpenMode {
    return settings.preview_open_modes?.[kind] ?? 'split'
  }

  /** Open a built-in preview in its own native window. */
  async function openPreviewWindow(content: PreviewWindowContent): Promise<boolean> {
    const args: Record<string, unknown> = {
      kind: content.kind,
      title: t(content.kind === 'files' ? 'previewPanel.switchFiles' : 'previewPanel.switchWeb'),
    }
    if (content.kind === 'files') {
      args.sourcePaneId = content.sourcePaneId
      if (content.initialPath) args.path = content.initialPath
    } else if (content.initialUrl) {
      args.url = content.initialUrl
    }
    try {
      await tauriInvoke('open_preview_window', args)
      return true
    } catch (error) {
      console.warn('[preview] failed to open native window', error)
      return false
    }
  }

  /** Open the built-in preview honoring the per-kind preference. */
  function openPreview(
    kind: 'files' | 'web',
    payload: PreviewOpenPayload = {},
    explicit?: PreviewOpenMode
  ) {
    const mode = resolvePreviewOpenMode(explicit, previewOpenModePref(kind), isTauri())
    if (mode === 'split') {
      deps.openOrFocusPreview(kind, payload)
      return
    }
    if (kind === 'files') {
      const sourcePaneId = activeTerminalSourcePane.value
      if (!sourcePaneId) {
        deps.toast?.warning(t('previewPanel.needActiveTerminal'))
        return
      }
      const tab = activeTab.value
      const cwd = tab && tab.type === 'terminal' ? (tab.cwd ?? '') : ''
      const content: PreviewWindowContent = {
        kind: 'files',
        sourcePaneId,
        initialPath: payload.path ?? (cwd || undefined),
      }
      if (mode === 'window') {
        void openPreviewWindow(content).then((opened) => {
          if (!opened) openPreviewFloat(content)
        })
        return
      }
      openPreviewFloat(content)
      return
    }
    const content: PreviewWindowContent = { kind: 'web', initialUrl: payload.url }
    if (mode === 'window') {
      void openPreviewWindow(content).then((opened) => {
        if (!opened) openPreviewFloat(content)
      })
      return
    }
    openPreviewFloat(content)
  }

  /** Merge a preview window into the workspace by splitting a live terminal. */
  async function dockPreviewWindow(request: PreviewDockRequest): Promise<PreviewDockOutcome> {
    const tab = activeTab.value
    if (!tab || tab.type !== 'terminal') return 'no-active-terminal'
    // The split target must be a live terminal: the backend binds the new
    // pane's sourcePaneId to it.
    const targetPaneId =
      activeTerminalLeaf.value?.paneId ??
      getAllLeaves(tab.layout).find((leaf) => paneKind(leaf) === 'terminal')?.paneId
    if (!targetPaneId) return 'no-active-terminal'

    const url = request.url?.trim()
    if (request.kind === 'web' && !url) return 'invalid-target'
    // A file browser from another session cannot reuse its absolute path.
    const sameSession = !!request.sourcePaneId && request.sourcePaneId === targetPaneId
    const payload =
      request.kind === 'files'
        ? { path: sameSession ? (request.path ?? '') : '' }
        : { url: url ?? '' }
    const inserted = await deps.splitPane.insertNonTerminalPane(
      request.kind,
      payload,
      'horizontal',
      targetPaneId
    )
    return inserted ? 'ok' : 'insert-failed'
  }

  /** Listen for preview windows dropped onto the main window. */
  function setupPreviewWindowDockListener(): () => void {
    return usePreviewDockReceiver({
      dock: dockPreviewWindow,
      closeWindow: async (windowLabel) => {
        await tauriInvoke('close_preview_window', { windowLabel })
      },
      notify: (outcome) => {
        if (outcome === 'no-active-terminal') {
          deps.toast?.warning(t('previewPanel.needActiveTerminal'))
        } else if (outcome === 'invalid-target') {
          deps.toast?.warning(t('previewWindow.dockEmptyTarget'))
        } else {
          deps.toast?.warning(t('previewWindow.dockFailed'))
        }
      },
    })
  }

  return {
    previewFloatContents,
    isLiveTerminalLeaf,
    getPreviewFloatContent,
    openPreviewFloat,
    previewOpenModePref,
    openPreviewWindow,
    openPreview,
    dockPreviewWindow,
    setupPreviewWindowDockListener,
  }
}
