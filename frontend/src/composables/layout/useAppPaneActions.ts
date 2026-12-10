import { nextTick, type Ref } from 'vue'
import type { Tab, TerminalTab, LeafPane } from '../../types/pane'
import { findLeaf, getAllLeaves, paneKind } from '../../types/pane'
import type { useSplitPane } from './useSplitPane'
import { setPendingFileReveal } from '../workspace/pendingFileReveal'
import { shellEscapePath } from '../../utils/shell'
import { buildRunCodeCommand } from '../../utils/runCodeCommand'
import type { SendDataFn } from '../../utils/frozenSend'
import type { PreviewOpenPayload } from '../workspace/usePreviewLauncher'

/**
 * Pane-level event handlers owned by the app shell: title / shell metadata,
 * preview links, file clicks and terminal insert-or-run requests.
 *
 * These only look up the owning tab and forward to split-pane or a pane ref;
 * they live here so `useAppCore` stays a thin orchestration surface.
 */
export function useAppPaneActions(opts: {
  tabs: Ref<Tab[]>
  activePaneId: Ref<string | null>
  splitPane: ReturnType<typeof useSplitPane>
  filesRefs: Record<string, any>
  webRefs: Record<string, any>
  persist: () => void
  getSendFn: () => SendDataFn | null
  toast: { warning: (message: string) => void }
  t: (key: string) => string
}) {
  const { tabs, activePaneId, splitPane, filesRefs, webRefs, persist, getSendFn, toast, t } = opts

  function onTitleChange(paneId: string, title: string) {
    // Find terminal tab containing this leaf pane
    const tab = tabs.value.find((t) => {
      if (t.type !== 'terminal') return false
      return !!findLeaf(t.layout, paneId)
    }) as TerminalTab | undefined
    if (tab) {
      const leaf = findLeaf(tab.layout, paneId)
      if (leaf) {
        leaf.title = title || 'Terminal'
        persist()
      }
    }
  }

  function onShellInfo(paneId: string, shellType: string) {
    // 步骤1：找到终端 Pane 所属的标签页和叶子节点。
    let matchingLeaf: LeafPane | null = null
    for (let tabIndex = 0; tabIndex < tabs.value.length; tabIndex += 1) {
      const candidateTab = tabs.value[tabIndex]
      if (candidateTab.type !== 'terminal') continue
      matchingLeaf = findLeaf(candidateTab.layout, paneId)
      if (matchingLeaf) break
    }
    if (!matchingLeaf || matchingLeaf.shell_type === shellType) return

    // 步骤2：保存后端识别出的 shell，供运行代码等功能生成正确命令。
    matchingLeaf.shell_type = shellType
    persist()
  }

  function onPreviewLink(leafPaneId: string, url: string) {
    const tab = tabs.value.find((t) => {
      if (t.type !== 'terminal') return false
      return !!findLeaf(t.layout, leafPaneId)
    }) as TerminalTab | undefined
    if (!tab) return

    const existing = getAllLeaves(tab.layout).find((l) => paneKind(l) === 'web')
    if (existing) {
      splitPane.focusPane(existing.paneId)
      nextTick(() => webRefs[existing.paneId]?.openFromWebUrl(url))
      return
    }
    void splitPane.insertNonTerminalPane('web', { url })
  }

  function openOrFocusPreview(kind: 'files' | 'web', payload: PreviewOpenPayload = {}) {
    const tabId = activePaneId.value
    if (!tabId) return
    const tab = tabs.value.find((t) => t.paneId === tabId)
    if (!tab || tab.type !== 'terminal') return

    const leaves = getAllLeaves(tab.layout)
    const existing = leaves.find((l) => paneKind(l) === kind)
    if (existing) {
      splitPane.focusPane(existing.paneId)
      return
    }
    const insert: PreviewOpenPayload =
      kind === 'files' ? { path: payload.path ?? (tab.cwd || '') } : { url: payload.url }
    void splitPane.insertNonTerminalPane(kind, insert)
  }

  async function openPluginPane(pluginId: string): Promise<boolean> {
    const tabId = activePaneId.value
    if (!tabId) return false
    const tab = tabs.value.find((t) => t.paneId === tabId)
    if (!tab || tab.type !== 'terminal') return false

    const existing = getAllLeaves(tab.layout).find(
      (l) => paneKind(l) === 'plugin' && l.pluginId === pluginId
    )
    if (existing) {
      splitPane.focusPane(existing.paneId)
      return true
    }
    return splitPane.insertNonTerminalPane('plugin', { pluginId })
  }

  function onFileClick(path: string, line?: number, column?: number, originPaneId?: string) {
    // Resolve relative paths against the pane that emitted the click: a
    // non-active split pane may have a different cwd than the active one.
    const tab =
      (originPaneId ? splitPane.findTabByPaneId(originPaneId) : null) ??
      tabs.value.find((t) => t.paneId === activePaneId.value)
    if (!tab || tab.type !== 'terminal') return

    const existing = getAllLeaves(tab.layout).find((l) => paneKind(l) === 'files')
    if (existing) {
      splitPane.focusPane(existing.paneId)
      nextTick(() =>
        filesRefs[existing.paneId]?.openFromTerminal(path, { line, column }, originPaneId)
      )
      return
    }
    void splitPane
      .insertNonTerminalPane('files', { path }, 'horizontal', originPaneId)
      .then((ok) => {
        if (!ok || (!line && !column)) return
        // insertNonTerminalPane splits the active tab and makes the new pane
        // active; the boot flow only has `path`, so stash the position here.
        const inserted = tabs.value.find((t) => t.paneId === activePaneId.value)
        if (inserted?.type === 'terminal') {
          setPendingFileReveal(inserted.activePaneId, { path, line, column })
        }
      })
  }

  function onTerminalInsertPath(e: Event) {
    const path = (e as CustomEvent<{ path: string }>).detail?.path
    if (!path) return
    const send = getSendFn()
    if (send) send(shellEscapePath(path) + ' ')
  }

  function onTerminalInsertText(e: Event) {
    const text = (e as CustomEvent<{ text: string }>).detail?.text
    if (!text) return
    const send = getSendFn()
    if (send) send(text)
  }

  function onTerminalRunCode(e: Event) {
    // 步骤1：读取文件路径和当前活动终端。
    const path = (e as CustomEvent<{ path: string }>).detail?.path
    if (!path || !activePaneId.value) return

    let activeTerminalTab: TerminalTab | null = null
    for (let tabIndex = 0; tabIndex < tabs.value.length; tabIndex += 1) {
      const candidateTab = tabs.value[tabIndex]
      if (candidateTab.paneId === activePaneId.value && candidateTab.type === 'terminal') {
        activeTerminalTab = candidateTab
        break
      }
    }
    if (!activeTerminalTab) return

    const activeLeaf = findLeaf(activeTerminalTab.layout, activeTerminalTab.activePaneId)
    const send = getSendFn()
    if (!activeLeaf || !send) return

    if (activeLeaf.shell_type === 'wsl') {
      toast.warning(t('terminal.wslRunCodeUnsupported'))
      return
    }

    // 步骤2：按活动 shell 生成命令，并发送回车立即执行。
    const command = buildRunCodeCommand(path, activeLeaf.shell_type ?? '')
    if (command) send(`${command}\r`)
  }

  return {
    onTitleChange,
    onShellInfo,
    onPreviewLink,
    openOrFocusPreview,
    openPluginPane,
    onFileClick,
    onTerminalInsertPath,
    onTerminalInsertText,
    onTerminalRunCode,
  }
}
