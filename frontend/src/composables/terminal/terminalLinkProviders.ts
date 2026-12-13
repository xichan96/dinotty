import { findTerminalFileLinks, type TerminalFileTarget } from '../../utils/terminalFileLink'
import type { LogicalTerminalLine } from '../../utils/terminalLogicalLine'

/**
 * Convert a match's string offsets to an xterm buffer range. Wrapped rows and
 * wide glyphs mean offsets are not cell columns, so both ends come from the
 * logical line's per-character cell map. The end is the cell after the last
 * character, matching the previous single-line behavior.
 */
function matchRange(line: LogicalTerminalLine, start: number, end: number) {
  const first = line.cells[start]
  const lastCell = line.cells[end - 1]
  if (!first || !lastCell) return null
  return {
    start: { x: first.x, y: first.y },
    end: { x: lastCell.x + lastCell.width, y: lastCell.y },
  }
}

export interface UrlLinkProviderCallbacks {
  /** Logical (soft-wrap aware) line, or undefined when the row is absent. */
  readLine: (bufferLineNumber: number) => LogicalTerminalLine | undefined
  /** Primary activation opens the URL directly. */
  onOpen: (url: string) => void
  /** Non-primary activation keeps the previous context-menu path. */
  onMenu: (url: string, x: number, y: number) => void
  /** Pointer hover tracking; null on leave. */
  onHover: (url: string | null) => void
}

/**
 * URL link provider shared by the terminal panes. Factored out of
 * `attach` so the click routing (primary opens, other buttons menu) and
 * the hover bookkeeping are unit-testable without a live xterm instance.
 */
export function createUrlLinkProvider(callbacks: UrlLinkProviderCallbacks) {
  return {
    provideLinks: (bufferLineNumber: number, callback: (links: any[] | undefined) => void) => {
      const line = callbacks.readLine(bufferLineNumber)
      if (!line) {
        callback(undefined)
        return
      }
      const text = line.text
      const regex =
        /(?:https?:\/\/[^\s"'<>]+|(?:www\.)[a-zA-Z0-9][-a-zA-Z0-9]*(?:\.[a-zA-Z]{2,})+(?:\/[^\s"'<>]*)?)/g
      const links: any[] = []
      let match
      while ((match = regex.exec(text)) !== null) {
        const raw = match[0]
        const uri = raw.startsWith('http') ? raw : `http://${raw}`
        const range = matchRange(line, match.index, match.index + raw.length)
        if (!range) continue
        links.push({
          range,
          text: uri,
          activate: (event: MouseEvent) => {
            // Primary click opens the link directly. Any other button
            // keeps the previous menu path so its action stays reachable.
            if (event.button === 0) {
              callbacks.onOpen(uri)
            } else {
              callbacks.onMenu(uri, event.clientX, event.clientY)
            }
          },
          hover: () => {
            callbacks.onHover(uri)
          },
          leave: () => {
            callbacks.onHover(null)
          },
        })
      }
      callback(links.length > 0 ? links : undefined)
    },
  }
}

export interface FilePathLinkProviderCallbacks {
  /** Logical (soft-wrap aware) line, or undefined when the row is absent. */
  readLine: (bufferLineNumber: number) => LogicalTerminalLine | undefined
  /** Any activation (left click) on a detected path. */
  onOpen: (target: TerminalFileTarget, x: number, y: number) => void
  /** Pointer hover tracking; null on leave. */
  onHover: (path: string | null) => void
}

/**
 * File-path link provider shared by the terminal panes. Factored out of
 * `attach` alongside `createUrlLinkProvider` so the detection regex and the
 * hover bookkeeping are unit-testable without a live xterm instance.
 */
export function createFilePathLinkProvider(callbacks: FilePathLinkProviderCallbacks) {
  return {
    provideLinks: (bufferLineNumber: number, callback: (links: any[] | undefined) => void) => {
      const line = callbacks.readLine(bufferLineNumber)
      if (!line) {
        callback(undefined)
        return
      }
      const links: any[] = []
      for (const match of findTerminalFileLinks(line.text)) {
        const range = matchRange(line, match.start, match.end)
        if (!range) continue
        links.push({
          range,
          text: match.raw,
          activate: (event: MouseEvent) => {
            callbacks.onOpen(
              { path: match.path, line: match.line, column: match.column },
              event.clientX,
              event.clientY
            )
          },
          hover: () => {
            callbacks.onHover(match.path)
          },
          leave: () => {
            callbacks.onHover(null)
          },
        })
      }
      callback(links.length > 0 ? links : undefined)
    },
  }
}
