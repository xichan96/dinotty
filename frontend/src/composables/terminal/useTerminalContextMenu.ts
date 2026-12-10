// Terminal context menu state and actions: selection-aware opening, link/file
// hover targeting, paste fallback, reveal-in-file-manager and link activation.
import { nextTick, ref } from 'vue'
import { authFetch, apiUrl } from '../shared/apiBase'
import { getApiBase } from '../shared/apiBase'
import { tauriInvoke } from '../app/useTransport'
import { openUrlInSystemBrowser } from '../../utils/openExternalUrl'
import { readClipboardWithFallback } from '../../utils/clipboardFallback'
import { resolveResponsiveToastPosition } from '../../utils/toastPosition'
import type { TerminalInstance } from './useTerminal'

export interface ContextMenuDeps {
  paneId: string
  getTerminal: () => TerminalInstance | null
  pasteFromClipboard: (text: string, autoEnter?: boolean, focusTerminal?: boolean) => boolean
  emitFileClick: (path: string, line?: number, column?: number) => void
  emitPreviewLink: (url: string) => void
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  toast: any
  t: (key: string) => string
}

export function useTerminalContextMenu(deps: ContextMenuDeps) {
  const menuVisible = ref(false)
  const menuX = ref(0)
  const menuY = ref(0)
  const menuSelectedText = ref('')
  const linkType = ref<'link' | 'file' | undefined>()
  const linkTarget = ref<string | undefined>()
  let linkLine: number | undefined
  let linkColumn: number | undefined
  const hoveredLinkUrl = ref<string | null>(null)
  const hoveredFilePath = ref<string | null>(null)

  function onContextMenu(e: MouseEvent) {
    const terminal = deps.getTerminal()
    if (!terminal) return
    const text = terminal.getSelection()
    if (terminal.isMouseModeEnabled() && !text) return
    menuSelectedText.value = text
    menuX.value = e.clientX
    menuY.value = e.clientY
    // Right-clicking a hovered link makes the single menu link-aware.
    if (hoveredLinkUrl.value) {
      linkType.value = 'link'
      linkTarget.value = hoveredLinkUrl.value
    } else if (hoveredFilePath.value) {
      linkType.value = 'file'
      linkTarget.value = hoveredFilePath.value
      linkLine = undefined
      linkColumn = undefined
    }
    menuVisible.value = true
  }

  function closeMenu() {
    menuVisible.value = false
    linkType.value = undefined
    linkTarget.value = undefined
    linkLine = undefined
    linkColumn = undefined
    hoveredLinkUrl.value = null
    hoveredFilePath.value = null
    nextTick(() => deps.getTerminal()?.focus())
  }

  function onMenuCopy() {
    // copy already handled in TerminalContextMenu
  }

  async function onMenuPaste() {
    const terminal = deps.getTerminal()
    if (!terminal) return
    // Focus before reading so the browser associates clipboard access here.
    terminal.focus()
    const { text, source } = await readClipboardWithFallback()
    if (text === null) {
      deps.toast.error(deps.t('mobileKb.pasteFailed'), {
        position: resolveResponsiveToastPosition(),
      })
      return
    }
    if (text === '') {
      deps.toast.info(deps.t('mobileKb.clipboardEmpty'), {
        position: resolveResponsiveToastPosition(),
      })
      return
    }
    deps.pasteFromClipboard(text, false)
    if (source === 'host') {
      console.info('[TerminalPane] Pasted from host clipboard fallback')
    }
  }

  function onMenuSelectAll() {
    deps.getTerminal()?.selectAll()
  }

  function onMenuOpenFile(path: string) {
    deps.emitFileClick(path, linkLine, linkColumn)
  }

  function onMenuOpenLink(url: string) {
    deps.emitPreviewLink(url)
  }

  function onMenuOpenInBrowser(url: string) {
    void openUrlInSystemBrowser(url)
  }

  async function onMenuRevealFile(path: string) {
    try {
      await getApiBase()
      const q = new URLSearchParams({ pane_id: deps.paneId, path })
      const res = await authFetch(apiUrl(`/api/workspace/resolve_abs?${q}`))
      if (!res.ok) throw new Error(`resolve_abs ${res.status}`)
      const { abs } = (await res.json()) as { abs: string }
      await tauriInvoke('reveal_path', { path: abs })
    } catch (err) {
      console.warn('[TerminalPane] reveal in file manager failed:', err)
      deps.toast.error(deps.t('terminal.revealFailed'), {
        position: resolveResponsiveToastPosition(),
      })
    }
  }

  function setPreviewLinkTarget(url: string, x?: number, y?: number) {
    linkType.value = 'link'
    linkTarget.value = url
    if (x != null && y != null) {
      menuX.value = x
      menuY.value = y
    }
    menuSelectedText.value = ''
    menuVisible.value = true
  }

  function setFileLinkTarget(path: string, line?: number, column?: number) {
    linkType.value = 'file'
    linkTarget.value = path
    linkLine = line
    linkColumn = column
    menuVisible.value = true
  }

  return {
    menuVisible,
    menuX,
    menuY,
    menuSelectedText,
    linkType,
    linkTarget,
    hoveredLinkUrl,
    hoveredFilePath,
    onContextMenu,
    closeMenu,
    onMenuCopy,
    onMenuPaste,
    onMenuSelectAll,
    onMenuOpenFile,
    onMenuOpenLink,
    onMenuOpenInBrowser,
    onMenuRevealFile,
    setPreviewLinkTarget,
    setFileLinkTarget,
  }
}
