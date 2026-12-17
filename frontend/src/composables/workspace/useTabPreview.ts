import type { Tab, PaneLayout } from '../../types/pane'
import { getAllLeaves, findLeaf } from '../../types/pane'
import type TerminalPane from '../../components/terminal/TerminalPane.vue'
import type { TerminalInstance } from '../terminal/useTerminal'
import { useDetachedWindowsStore } from '../../stores/detachedWindowsStore'

const MAX_PREVIEW_ROWS = 28
const MAX_PREVIEW_COLS = 120 // beyond this, preview chars are <2px wide and invisible

/** Recursive node for split-pane preview layout */
export interface PanePreviewNode {
  html: string
  direction: 'horizontal' | 'vertical'
  children: PanePreviewNode[]
  ratio: number
}

export interface TabCard {
  paneId: string
  index: number
  title: string
  type: 'terminal' | 'plugin'
  previewImage: string | null
  textContent: string
  htmlContent: string | PanePreviewNode
  pluginIcon?: string
  splitCount: number
  /** The tab is open in its own native window on this client. */
  detached?: boolean
  /** Native window title, when the Rust registry reported one. */
  windowLabel?: string | null
}

// P2: canvas screenshot disabled by default
const ENABLE_CANVAS_PREVIEW = false

/** Convert xterm color value to CSS color string */
function colorToCss(
  colorValue: number,
  isRGB: boolean,
  isDefault: boolean,
  isPalette: boolean,
  defaultCss: string,
  themeColors?: string[]
): string {
  if (isDefault) return defaultCss
  if (isRGB) {
    const r = (colorValue >> 16) & 0xff
    const g = (colorValue >> 8) & 0xff
    const b = colorValue & 0xff
    return `rgb(${r},${g},${b})`
  }
  if (isPalette && themeColors && colorValue < themeColors.length) {
    return themeColors[colorValue]
  }
  return defaultCss
}

/** Capture terminal buffer as color-aware HTML */
function captureColoredHtml(terminal: TerminalInstance): string {
  const xterm = terminal.xterm
  if (!xterm) return ''

  const buffer = xterm.buffer.active
  const totalRows = buffer.length
  const startRow = Math.max(0, totalRows - MAX_PREVIEW_ROWS)

  // Get theme colors from xterm options
  const theme = (xterm.options as any).theme ?? {}
  const themeColors: string[] = [
    theme.black ?? '#000000',
    theme.red ?? '#e06c75',
    theme.green ?? '#98c379',
    theme.yellow ?? '#e5c07b',
    theme.blue ?? '#61afef',
    theme.magenta ?? '#c678dd',
    theme.cyan ?? '#56b6c2',
    theme.white ?? '#abb2bf',
    theme.brightBlack ?? '#5c6370',
    theme.brightRed ?? '#e06c75',
    theme.brightGreen ?? '#98c379',
    theme.brightYellow ?? '#e5c07b',
    theme.brightBlue ?? '#61afef',
    theme.brightMagenta ?? '#c678dd',
    theme.brightCyan ?? '#56b6c2',
    theme.brightWhite ?? '#ffffff',
  ]
  const defaultFg = theme.foreground ?? '#abb2bf'

  const parts: string[] = []
  let lastFg = ''

  for (let row = startRow; row < totalRows; row++) {
    const line = buffer.getLine(row)
    if (!line) continue

    const cols = Math.min(line.length, MAX_PREVIEW_COLS)
    let hasContent = false

    for (let col = 0; col < cols; col++) {
      const cell = line.getCell(col)
      if (!cell) continue

      const char = cell.getChars() || ' '
      if (char !== ' ') hasContent = true

      const fgValue = cell.getFgColor()
      const fg = colorToCss(
        fgValue,
        cell.isFgRGB(),
        cell.isFgDefault(),
        cell.isFgPalette(),
        defaultFg,
        themeColors
      )

      if (fg !== lastFg) {
        if (lastFg) parts.push('</span>')
        parts.push(`<span style="color:${fg}">`)
        lastFg = fg
      }

      // Escape HTML special chars
      if (char === '&') parts.push('&amp;')
      else if (char === '<') parts.push('&lt;')
      else if (char === '>') parts.push('&gt;')
      else parts.push(char)
    }

    if (lastFg) {
      parts.push('</span>')
      lastFg = ''
    }
    if (hasContent || row < totalRows - 1) {
      parts.push('\n')
    }
  }

  return parts.join('').trimEnd()
}

function captureCanvasPreview(terminal: TerminalInstance): string | null {
  const canvas = terminal.xterm?.element?.querySelector('canvas')
  if (!canvas) return null
  try {
    const tmpCanvas = document.createElement('canvas')
    tmpCanvas.width = 400
    tmpCanvas.height = 250
    const ctx = tmpCanvas.getContext('2d')
    if (!ctx) return null
    ctx.drawImage(canvas, 0, 0, 400, 250)
    return tmpCanvas.toDataURL('image/jpeg', 0.6)
  } catch {
    return null
  }
}

/**
 * Terminal leaves are registered in `termRefs` by every PaneContent kind
 * (terminal, files, web), so a non-terminal ref has no `getTerminal()`.
 */
function terminalFromRef(ref: unknown): TerminalInstance | null {
  const candidate = ref as { getTerminal?: () => TerminalInstance | null } | null | undefined
  return typeof candidate?.getTerminal === 'function' ? candidate.getTerminal() : null
}

function capturePreview(terminal: TerminalInstance | null): {
  image: string | null
  html: string
} {
  if (!terminal) return { image: null, html: '' }
  const html = captureColoredHtml(terminal)
  const image = ENABLE_CANVAS_PREVIEW ? captureCanvasPreview(terminal) : null
  return { image, html }
}

/** Recursively capture a single pane node (leaf or split) */
function capturePaneNode(
  node: PaneLayout,
  termRefs: Record<string, InstanceType<typeof TerminalPane>>
): PanePreviewNode {
  if (node.type === 'leaf') {
    const terminal = terminalFromRef(termRefs[node.paneId])
    return {
      html: terminal ? captureColoredHtml(terminal) : '',
      direction: 'horizontal',
      children: [],
      ratio: node.ratio,
    }
  }
  // SplitPane — recursively capture children
  return {
    html: '',
    ratio: 1,
    direction: node.direction,
    children: node.children.map((child, i) => ({
      ...capturePaneNode(child, termRefs),
      ratio: node.ratios[i] ?? 1 / node.children.length,
    })),
  }
}

/** Capture the full pane layout tree for a tab, collapsing single-pane to string */
function capturePaneLayout(
  layout: PaneLayout,
  termRefs: Record<string, InstanceType<typeof TerminalPane>>
): string | PanePreviewNode {
  const leaves = getAllLeaves(layout)
  if (leaves.length <= 1) {
    // Single pane — return plain HTML string (no split layout needed)
    const terminal = terminalFromRef(leaves[0] ? termRefs[leaves[0].paneId] : undefined)
    return terminal ? captureColoredHtml(terminal) : ''
  }
  return capturePaneNode(layout, termRefs)
}

/** Cache for plugin preview images to avoid re-capturing */
const pluginPreviewCache = new Map<string, string>()

/** Per-pane timestamp of last preview capture for throttling */
const pluginPreviewLastCapture = new Map<string, number>()

/** Minimum interval (ms) between preview captures for the same pane */
const PREVIEW_THROTTLE_MS = 1000

/** Visually-relevant CSS properties for preview capture (avoids iterating ~300 computed props) */
const PREVIEW_STYLE_PROPS = [
  'display',
  'position',
  'top',
  'left',
  'right',
  'bottom',
  'width',
  'height',
  'min-width',
  'min-height',
  'max-width',
  'max-height',
  'margin',
  'padding',
  'border',
  'border-radius',
  'background',
  'background-color',
  'color',
  'opacity',
  'font',
  'font-size',
  'font-weight',
  'font-family',
  'line-height',
  'text-align',
  'text-decoration',
  'white-space',
  'overflow',
  'flex',
  'flex-direction',
  'flex-wrap',
  'justify-content',
  'align-items',
  'gap',
  'grid',
  'grid-template-columns',
  'grid-template-rows',
  'box-shadow',
  'outline',
]

/** Capture a plugin DOM element as a preview image using native Canvas API */
function capturePluginPreview(paneId: string): Promise<string | null> {
  try {
    const el = document.querySelector<HTMLElement>(`[data-plugin-pane-id="${paneId}"]`)
    if (!el) return Promise.resolve(null)

    const rect = el.getBoundingClientRect()
    if (rect.width === 0 || rect.height === 0) return Promise.resolve(null)

    // Clone the element and inline only visually-relevant computed styles for foreignObject
    const clone = el.cloneNode(true) as HTMLElement
    const inlineStyles = (source: Element, target: Element) => {
      const computed = window.getComputedStyle(source)
      let cssText = ''
      for (const prop of PREVIEW_STYLE_PROPS) {
        cssText += `${prop}:${computed.getPropertyValue(prop)};`
      }
      ;(target as HTMLElement).style.cssText = cssText
      const srcChildren = source.children
      const tgtChildren = target.children
      for (let i = 0; i < srcChildren.length && i < tgtChildren.length; i++) {
        inlineStyles(srcChildren[i], tgtChildren[i])
      }
    }
    inlineStyles(el, clone)

    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${rect.width}" height="${rect.height}">
      <foreignObject width="100%" height="100%">
        ${new XMLSerializer().serializeToString(clone)}
      </foreignObject>
    </svg>`

    const canvas = document.createElement('canvas')
    const scale = 400 / rect.width
    canvas.width = 400
    canvas.height = Math.round(rect.height * scale)
    const ctx = canvas.getContext('2d')
    if (!ctx) return Promise.resolve(null)

    const img = new Image()
    const blob = new Blob([svg], { type: 'image/svg+xml;charset=utf-8' })
    const url = URL.createObjectURL(blob)

    return new Promise<string | null>((resolve) => {
      img.onload = () => {
        ctx.drawImage(img, 0, 0, canvas.width, canvas.height)
        URL.revokeObjectURL(url)
        resolve(canvas.toDataURL('image/jpeg', 0.6))
      }
      img.onerror = () => {
        URL.revokeObjectURL(url)
        resolve(null)
      }
      img.src = url
    })
  } catch {
    return Promise.resolve(null)
  }
}

/** Refresh the cached preview for a plugin tab (call when tab becomes active) */
export async function refreshPluginPreview(paneId: string): Promise<void> {
  const now = Date.now()
  const last = pluginPreviewLastCapture.get(paneId) ?? 0
  if (now - last < PREVIEW_THROTTLE_MS) return
  pluginPreviewLastCapture.set(paneId, now)
  const preview = await capturePluginPreview(paneId)
  if (preview) {
    pluginPreviewCache.set(paneId, preview)
  }
}

/** Remove a plugin preview from cache (call when plugin tab is closed) */
export function invalidatePluginPreview(paneId: string): void {
  pluginPreviewCache.delete(paneId)
}

export function useTabPreview() {
  const detachedStore = useDetachedWindowsStore()

  function captureAll(
    tabs: Tab[],
    termRefs: Record<string, InstanceType<typeof TerminalPane>>
  ): TabCard[] {
    return tabs.map((tab, index) => {
      const detached = detachedStore.isDetached(tab.paneId)
      const windowLabel = detachedStore.windowTitleOf(tab.paneId)

      if (tab.type === 'plugin') {
        return {
          paneId: tab.paneId,
          index: index + 1,
          title: tab.title,
          type: 'plugin',
          previewImage: pluginPreviewCache.get(tab.paneId) ?? null,
          textContent: '',
          htmlContent: '',
          splitCount: 0,
          detached,
          windowLabel,
        }
      }

      // A detached tab has no TerminalPane in this window to read a buffer
      // from. Skip the capture entirely rather than rendering an empty frame;
      // Mission Control shows a placeholder for these cards.
      if (detached) {
        const leaves = getAllLeaves(tab.layout)
        const activeLeaf = findLeaf(tab.layout, tab.activePaneId) ?? leaves[0]
        return {
          paneId: tab.paneId,
          index: index + 1,
          title: tab.customTitle || activeLeaf.title,
          type: 'terminal',
          previewImage: null,
          textContent: '',
          htmlContent: '',
          splitCount: leaves.length,
          detached: true,
          windowLabel,
        }
      }

      // Terminal tab
      const leaves = getAllLeaves(tab.layout)
      const activeLeaf = findLeaf(tab.layout, tab.activePaneId) ?? leaves[0]
      const activeTerminal = terminalFromRef(termRefs[activeLeaf.paneId])
      const image =
        activeTerminal && ENABLE_CANVAS_PREVIEW ? captureCanvasPreview(activeTerminal) : null
      const htmlContent = capturePaneLayout(tab.layout, termRefs)

      return {
        paneId: tab.paneId,
        index: index + 1,
        title: tab.customTitle || activeLeaf.title,
        type: 'terminal',
        previewImage: image,
        textContent: '',
        htmlContent,
        splitCount: leaves.length,
        detached,
        windowLabel,
      }
    })
  }

  return { captureAll, capturePreview }
}
