// Touch selection for a terminal pane: long-press word selection, drag
// selection, selection handles and edge auto-scroll. Extracted from TerminalPane;
// the host supplies the terminal instance, container, context-menu refs.
import { ref, type Ref } from 'vue'
import { copyToClipboard } from '../../utils/clipboard'
import type { Terminal } from '@xterm/xterm'
import type { TerminalInstance } from './useTerminal'

export interface TouchSelectionDeps {
  getTerminal: () => TerminalInstance | null
  container: () => HTMLElement | null
  menuVisible: Ref<boolean>
  menuX: Ref<number>
  menuY: Ref<number>
  menuSelectedText: Ref<string>
}

export function useTerminalTouchSelection(deps: TouchSelectionDeps) {
  const term = deps.getTerminal
  const { menuVisible, menuX, menuY, menuSelectedText } = deps

  let longPressTimer: ReturnType<typeof setTimeout> | null = null
  let longPressStartX = 0
  let longPressStartY = 0
  let longPressFired = false
  let touchScrolling = false

  // Selection handles state
  const handlesVisible = ref(false)
  const handleStartX = ref(0)
  const handleStartY = ref(0)
  const handleEndX = ref(0)
  const handleEndY = ref(0)
  let selAnchorRow = 0
  let selAnchorCol = 0
  // Long-pressed word range — keeps the whole word selected regardless of drag
  // direction (DT8 #2). selWordRow < 0 means "no active word selection".
  let selWordRow = -1
  let selWordStartCol = -1
  let selWordEndCol = -1
  let dragHandle: 'start' | 'end' | null = null
  let selectionTouched = false

  // Edge auto-scroll during selection drag (A4) — repeating scroll while the
  // finger is held in the top/bottom edge band, so selection can extend past the
  // visible viewport. lastDrag* hold the RAW (unclamped) touch coords: edge
  // detection needs the real off-edge position, while selection math clamps.
  let autoScrollTimer: ReturnType<typeof setInterval> | null = null
  let lastDragClientX = 0
  let lastDragClientY = 0
  const EDGE_SCROLL_ZONE_CELLS = 1.5
  const EDGE_SCROLL_INTERVAL_MS = 60

  // Link context menu state
  // Position parsed from a `file:line:col` term() link; applies only to the
  // link that produced the current menu.
  // Last URL the pointer hovered. Right-click consults it so the single
  // context menu is link-aware; cleared on leave and on menu close (#306).
  // Last file path the pointer hovered — same right-click duty for file links.

  const DT8_TOUCH_DEBUG =
    import.meta.env.DEV &&
    typeof localStorage !== 'undefined' &&
    localStorage.getItem('dt8-touch-select-debug') === '1'

  function debugTouchSelect(branch: string, data: Record<string, unknown>) {
    if (DT8_TOUCH_DEBUG) console.debug('[dt8-touch-select]', branch, data)
  }

  const getTerminal = () => term()
  // Cached cell dimensions for touch selection
  let cachedCellW = 0
  let cachedCellH = 0
  let cachedScreenRect: DOMRect | null = null

  type ScreenCellGeometry = { cellW: number; cellH: number; screenRect: DOMRect }

  function getScreenCellGeometry(
    xt: NonNullable<TerminalInstance['xterm']>
  ): ScreenCellGeometry | null {
    const screen = xt.element?.querySelector('.xterm-screen') as HTMLElement | null
    if (!screen) {
      debugTouchSelect('geometry:null-screen', { cols: xt.cols, rows: xt.rows })
      return null
    }
    const screenRect = screen.getBoundingClientRect()
    if (screenRect.width <= 0 || screenRect.height <= 0 || xt.cols <= 0 || xt.rows <= 0) {
      debugTouchSelect('geometry:null-rect', {
        width: screenRect.width,
        height: screenRect.height,
        cols: xt.cols,
        rows: xt.rows,
      })
      return null
    }
    const cellW = screenRect.width / xt.cols
    const cellH = screenRect.height / xt.rows
    if (!(cellW > 0) || !(cellH > 0)) {
      debugTouchSelect('geometry:null-cell', {
        cellW,
        cellH,
        width: screenRect.width,
        height: screenRect.height,
        cols: xt.cols,
        rows: xt.rows,
      })
      return null
    }
    return { cellW, cellH, screenRect }
  }

  function cacheCellDims(geom?: ScreenCellGeometry) {
    const xt = term()?.xterm
    if (!xt) return false
    const geometry = geom ?? getScreenCellGeometry(xt)
    if (!geometry) return false
    cachedCellW = geometry.cellW
    cachedCellH = geometry.cellH
    cachedScreenRect = geometry.screenRect
    return true
  }

  function touchToBufferPos(clientX: number, clientY: number): { col: number; row: number } | null {
    const xt = term()?.xterm
    if (!xt || !cachedScreenRect || !cachedCellW || !cachedCellH) return null
    const col = Math.max(0, Math.floor((clientX - cachedScreenRect.left) / cachedCellW))
    const row = Math.max(0, Math.floor((clientY - cachedScreenRect.top) / cachedCellH))
    return { col: Math.min(col, xt.cols - 1), row: Math.min(row, xt.rows - 1) }
  }

  function findWordAt(bufferRow: number, col: number): { start: number; length: number } | null {
    const xt = term()?.xterm
    if (!xt) return null
    const line = xt.buffer.active.getLine(bufferRow)
    if (!line) return null
    const lineText = line.translateToString(true)
    if (!lineText) return null
    const wordRegex = /[\w.:/@-]+/g
    let match: RegExpExecArray | null
    while ((match = wordRegex.exec(lineText)) !== null) {
      if (col >= match.index && col < match.index + match[0].length) {
        return { start: match.index, length: match[0].length }
      }
    }
    return null
  }

  function calcSelectionLength(
    startCol: number,
    startRow: number,
    endCol: number,
    endRow: number
  ): number {
    const xt = term()?.xterm
    if (!xt) return 0
    const cols = xt.cols
    if (startRow === endRow) {
      return Math.max(1, endCol - startCol + 1)
    }
    // xterm.js wraps at `cols` columns — use cols for intermediate lines, not content length
    let len = cols - startCol
    for (let r = startRow + 1; r < endRow; r++) {
      len += cols
    }
    len += Math.min(endCol + 1, cols)
    return Math.max(1, len)
  }

  // True if buffer position (r1,c1) is strictly before (r2,c2).
  function beforePos(r1: number, c1: number, r2: number, c2: number): boolean {
    return r1 < r2 || (r1 === r2 && c1 < c2)
  }

  function updateSelectionTo(clientX: number, clientY: number) {
    const xt = term()?.xterm
    if (!xt) return
    const pos = touchToBufferPos(clientX, clientY)
    if (!pos) return
    const endRow = xt.buffer.active.viewportY + pos.row
    const endCol = pos.col
    // Always keep the originally long-pressed word fully selected, regardless of
    // drag direction: span from the earlier of {drag point, word start} to the
    // later of {drag point, word end}. Leftward drag used to anchor at the word
    // start and drop the word body (DT8 #2).
    let loR = endRow
    let loC = endCol
    let hiR = endRow
    let hiC = endCol
    if (selWordRow >= 0) {
      if (beforePos(selWordRow, selWordStartCol, loR, loC)) {
        loR = selWordRow
        loC = selWordStartCol
      }
      if (beforePos(hiR, hiC, selWordRow, selWordEndCol)) {
        hiR = selWordRow
        hiC = selWordEndCol
      }
    }
    xt.select(loC, loR, calcSelectionLength(loC, loR, hiC, hiR))
    // Keep selStart pointing at the selection's low point so the handle-drag
    // 'end' anchor stays consistent after a leftward drag.
    term()!.selStartRow = loR
    term()!.selStartCol = loC
  }

  function bufferToPixel(col: number, bufferRow: number): { x: number; y: number } {
    const xt = term()?.xterm
    if (!xt || !cachedScreenRect || !cachedCellW || !cachedCellH) return { x: 0, y: 0 }
    const viewportY = xt.buffer.active.viewportY
    const row = bufferRow - viewportY
    return {
      x: cachedScreenRect.left + col * cachedCellW,
      y: cachedScreenRect.top + row * cachedCellH,
    }
  }

  function selectionToPixelCoords(): {
    start: { x: number; y: number }
    end: { x: number; y: number }
  } {
    const xt = term()?.xterm
    if (!xt) return { start: { x: 0, y: 0 }, end: { x: 0, y: 0 } }
    const selection = xt.getSelectionPosition()
    if (!selection) return { start: { x: 0, y: 0 }, end: { x: 0, y: 0 } }
    // getSelectionPosition() returns 0-based coordinates (despite type definition saying 1-based)
    // start handle: left edge of first selected char
    // end handle: right edge of last selected char (end.x is one past last selected)
    const start = bufferToPixel(selection.start.x, selection.start.y)
    const end = bufferToPixel(selection.end.x, selection.end.y)
    return { start, end }
  }

  // Mobile long-press to start touch selection
  function onTouchStart(e: TouchEvent) {
    if (!term()) return
    if (handlesVisible.value) return // selection mode active, don't start new long-press
    if (longPressTimer) clearTimeout(longPressTimer)
    longPressFired = false
    selWordRow = -1
    touchScrolling = false
    term()!.touchMoved = false
    const touch = e.touches[0]
    longPressStartX = touch.clientX
    longPressStartY = touch.clientY
    longPressTimer = setTimeout(() => {
      const xt = term()?.xterm
      if (!xt) return
      const geom = getScreenCellGeometry(xt)
      if (!geom) return

      const wordPos = selectWordAtTouch(longPressStartX, longPressStartY, geom)
      if (!wordPos) return

      // Enter selection mode
      cacheCellDims(geom)
      term()!.inTouchSelection = true
      term()!.selStartRow = wordPos.bufferRow
      term()!.selStartCol = wordPos.startCol
      selAnchorRow = wordPos.bufferRow
      selAnchorCol = wordPos.startCol
      selWordRow = wordPos.bufferRow
      selWordStartCol = wordPos.startCol
      selWordEndCol = wordPos.endCol
      longPressFired = true // set only after a word is actually selected (DT8 #5)
      selectionTouched = false

      // Show handles at selection boundaries
      const coords = selectionToPixelCoords()
      handleStartX.value = coords.start.x
      handleStartY.value = coords.start.y
      handleEndX.value = coords.end.x
      handleEndY.value = coords.end.y
      handlesVisible.value = true
      dragHandle = null

      // Also show context menu (standard long-press UX)
      const text = term()!.getSelection()
      menuSelectedText.value = text
      menuX.value = longPressStartX
      menuY.value = longPressStartY
      menuVisible.value = true
    }, 500)
  }

  function buildColumnMaps(
    line: NonNullable<ReturnType<Terminal['buffer']['active']['getLine']>>,
    cols: number
  ) {
    const colToStrIdx: number[] = new Array(cols)
    const strIdxToCol: number[] = []
    let strIdx = 0
    let lastStartStrIdx = -1
    for (let col = 0; col < cols; col++) {
      const cell = line.getCell(col)
      const width = cell ? cell.getWidth() : 1
      if (width === 0) {
        // continuation column of the previous wide char — shares that char's start index
        colToStrIdx[col] = lastStartStrIdx
        continue
      }
      const codeUnits = cell?.getChars().length || 1
      lastStartStrIdx = strIdx
      colToStrIdx[col] = strIdx
      for (let i = 0; i < codeUnits; i++) strIdxToCol[strIdx + i] = col
      strIdx += codeUnits
    }
    return { colToStrIdx, strIdxToCol }
  }

  function selectWordAtTouch(
    clientX: number,
    clientY: number,
    geom: ScreenCellGeometry
  ): { bufferRow: number; startCol: number; endCol: number } | null {
    const xterm = term()?.xterm
    if (!xterm) {
      debugTouchSelect('select:null-xterm', {})
      return null
    }

    const col = Math.floor((clientX - geom.screenRect.left) / geom.cellW)
    const row = Math.floor((clientY - geom.screenRect.top) / geom.cellH)
    const geometryFacts = {
      cellW: geom.cellW,
      cellH: geom.cellH,
      screenLeft: geom.screenRect.left,
      screenTop: geom.screenRect.top,
      screenWidth: geom.screenRect.width,
      screenHeight: geom.screenRect.height,
      col,
      row,
      cols: xterm.cols,
      rows: xterm.rows,
    }

    if (col < 0 || row < 0 || col >= xterm.cols || row >= xterm.rows) {
      debugTouchSelect('select:out-of-bounds', geometryFacts)
      return null
    }

    const buffer = xterm.buffer.active
    const bufferRow = buffer.viewportY + row
    const line = buffer.getLine(bufferRow)
    if (!line) {
      debugTouchSelect('select:null-line', { ...geometryFacts, bufferRow })
      return null
    }

    const lineText = line.translateToString(true)
    if (!lineText) {
      debugTouchSelect('select:empty-line', { ...geometryFacts, bufferRow })
      return null
    }

    const { colToStrIdx, strIdxToCol } = buildColumnMaps(line, xterm.cols)
    const strCol = colToStrIdx[col]
    if (strCol === undefined || strCol < 0) {
      debugTouchSelect('select:no-word', { ...geometryFacts, bufferRow })
      return null
    }

    const wordRegex = /[\w.:/@-]+|[一-鿿]+/g
    let match: RegExpExecArray | null
    while ((match = wordRegex.exec(lineText)) !== null) {
      if (strCol >= match.index && strCol < match.index + match[0].length) {
        const startCol = strIdxToCol[match.index]
        const lastStrIdx = match.index + match[0].length - 1
        const lastCol = strIdxToCol[lastStrIdx]
        if (startCol == null || lastCol == null) return null
        const lastWidth = line.getCell(lastCol)?.getWidth() ?? 1
        const columnLength = lastCol - startCol + Math.max(lastWidth, 1)
        const endCol = startCol + columnLength - 1
        xterm.select(startCol, bufferRow, columnLength)
        debugTouchSelect('select:success', {
          ...geometryFacts,
          bufferRow,
          startCol,
          length: columnLength,
        })
        return { bufferRow, startCol, endCol }
      }
    }
    debugTouchSelect('select:no-word', { ...geometryFacts, bufferRow })
    return null
  }

  // Clamp a client Y into the term() screen so the selection endpoint always
  // lands on visible content (A3) — prevents the drag from "leaking" into the
  // input row / status bar below the term()!. Edge auto-scroll (A4) reveals the
  // off-screen content instead.
  function clampClientYToScreen(clientY: number): number {
    if (!cachedScreenRect) return clientY
    return Math.min(Math.max(clientY, cachedScreenRect.top), cachedScreenRect.bottom - 1)
  }

  // Which edge band the RAW touch Y sits in: -1 = top (scroll up), 1 = bottom
  // (scroll down), 0 = middle (no auto-scroll).
  function edgeScrollDir(clientY: number): -1 | 0 | 1 {
    if (!cachedScreenRect || !cachedCellH) return 0
    const zone = cachedCellH * EDGE_SCROLL_ZONE_CELLS
    if (clientY < cachedScreenRect.top + zone) return -1
    if (clientY > cachedScreenRect.bottom - zone) return 1
    return 0
  }

  function stopAutoScroll() {
    if (autoScrollTimer) {
      clearInterval(autoScrollTimer)
      autoScrollTimer = null
    }
  }

  function startAutoScrollIfEdge() {
    if (edgeScrollDir(lastDragClientY) !== 0) {
      if (!autoScrollTimer) autoScrollTimer = setInterval(autoScrollTick, EDGE_SCROLL_INTERVAL_MS)
    } else {
      stopAutoScroll()
    }
  }

  // Re-extend the selection to the current (clamped) drag point without touching
  // lastDrag* — used by both live touch/handle drag and the auto-scroll timer.
  function applyTouchSelection(clientX: number, clientY: number) {
    updateSelectionTo(clientX, clampClientYToScreen(clientY))
    menuSelectedText.value = term()!.xterm?.getSelection() ?? ''
    const coords = selectionToPixelCoords()
    handleStartX.value = coords.start.x
    handleStartY.value = coords.start.y
    handleEndX.value = coords.end.x
    handleEndY.value = coords.end.y
  }

  function autoScrollTick() {
    const xt = term()?.xterm
    if (!xt) {
      stopAutoScroll()
      return
    }
    const dir = edgeScrollDir(lastDragClientY)
    if (dir === 0) {
      stopAutoScroll()
      return
    }
    const before = xt.buffer.active.viewportY
    xt.scrollLines(dir)
    if (xt.buffer.active.viewportY === before) {
      stopAutoScroll()
      return
    } // hit top/bottom
    if (dragHandle) {
      applyHandleDrag(lastDragClientX, lastDragClientY)
    } else if (term()?.inTouchSelection) {
      applyTouchSelection(lastDragClientX, lastDragClientY)
    } else {
      stopAutoScroll()
    }
  }

  function onTouchMove(e: TouchEvent) {
    if (dragHandle) return // handle drag in progress, ignore term() touch
    if (term()?.inTouchSelection) {
      e.preventDefault()
      if (!selectionTouched) {
        selectionTouched = true
        menuVisible.value = false // Close menu when user starts adjusting
      }
      const touch = e.touches[0]
      lastDragClientX = touch.clientX
      lastDragClientY = touch.clientY
      applyTouchSelection(touch.clientX, touch.clientY)
      startAutoScrollIfEdge()
      return
    }
    const touch = e.touches[0]
    // Cancel long-press timer on any movement > 10px
    if (longPressTimer && !longPressFired) {
      if (
        Math.abs(touch.clientX - longPressStartX) > 10 ||
        Math.abs(touch.clientY - longPressStartY) > 10
      ) {
        clearTimeout(longPressTimer)
        longPressTimer = null
      }
    }
    // Detect scroll gesture (vertical movement > horizontal) —
    // dispatch term()-scroll so App.vue's keyboard guard works.
    // The viewport handlers in useTerminal.ts don't fire because
    // .xterm-screen overlays .xterm-viewport in the DOM.
    if (!touchScrolling) {
      const dx = Math.abs(touch.clientX - longPressStartX)
      const dy = Math.abs(touch.clientY - longPressStartY)
      if (dy > dx && dy > 15) {
        touchScrolling = true
        if (term()) term()!.touchMoved = true
        ;(e.currentTarget as HTMLElement).dispatchEvent(
          new CustomEvent('terminal-scroll', { bubbles: true })
        )
      }
    }
  }

  function onTouchEnd(e: TouchEvent) {
    if (dragHandle) return // handle drag in progress, ignore term() touch
    if (term()?.inTouchSelection) {
      e.preventDefault()
      stopAutoScroll()
      term()!.inTouchSelection = false
      const text = term()!.xterm?.getSelection() ?? ''
      const target = e.currentTarget as HTMLElement
      if (text) {
        // Dispatch synchronously (not inside the copy .then()) so App.vue's
        // onTerminalTouch sees scrollGestureDetected before it decides whether
        // to show the on-screen keyboard toolbar — an async dispatch arrives
        // after kbVisible is already set, causing a visible flash.
        target.dispatchEvent(new CustomEvent('terminal-scroll', { bubbles: true }))
        void copyToClipboard(text).then(
          () => debugTouchSelect('copy:touch-end', { success: true }),
          () => debugTouchSelect('copy:touch-end', { success: false })
        )
      }
      menuSelectedText.value = text
      if (selectionTouched) {
        if (text) {
          // User dragged to adjust → show menu at end handle (clamp into
          // viewport so it doesn't render under the bottom status bar, A3)
          menuX.value = handleEndX.value
          menuY.value = Math.min(handleEndY.value + 24, window.innerHeight - 8)
          menuVisible.value = true
        } else {
          handlesVisible.value = false
        }
      }
      // If not touched: menu already visible from long press, keep it
      selectionTouched = false
      longPressFired = false
      return
    }
    if (longPressFired) {
      // A long-press that entered selection mode is handled in the branch above;
      // reaching here means it did not — just clear the flag (DT8 #5).
      longPressFired = false
    }
    if (longPressTimer) {
      clearTimeout(longPressTimer)
      longPressTimer = null
    }
    if (touchScrolling) {
      touchScrolling = false
      ;(e.currentTarget as HTMLElement).dispatchEvent(
        new CustomEvent('terminal-scroll', { bubbles: true })
      )
    }
  }

  function onTouchCancel() {
    stopAutoScroll()
    if (longPressTimer) {
      clearTimeout(longPressTimer)
      longPressTimer = null
    }
    longPressFired = false
    touchScrolling = false
    selectionTouched = false
    dragHandle = null
    if (term()) term()!.inTouchSelection = false
    handlesVisible.value = false
  }

  // Handle drag from selection handles
  function onHandleDrag(handle: 'start' | 'end', clientX: number, clientY: number) {
    const xt = term()?.xterm
    if (!xt) return
    selectionTouched = true
    if (!dragHandle) {
      dragHandle = handle
      // Block scroll handler during handle drag
      term()!.inTouchSelection = true
      menuVisible.value = false
      if (handle === 'end') {
        selAnchorRow = term()!.selStartRow
        selAnchorCol = term()!.selStartCol
      } else {
        const selPos = xt.getSelectionPosition()
        if (selPos) {
          selAnchorRow = selPos.end.y
          selAnchorCol = selPos.end.x - 1 // end.x is one past last selected
        }
      }
    }
    lastDragClientX = clientX
    lastDragClientY = clientY
    applyHandleDrag(clientX, clientY)
    startAutoScrollIfEdge()
  }

  // Extend the handle-drag selection to the (clamped) point. Anchor is already
  // fixed in selAnchorRow/Col by onHandleDrag's init block. Does not touch
  // lastDrag* — safe to call from the auto-scroll timer.
  function applyHandleDrag(clientX: number, clientY: number) {
    const xt = term()?.xterm
    if (!xt) return
    const pos = touchToBufferPos(clientX, clampClientYToScreen(clientY))
    if (!pos) return
    // Convert viewport-relative to absolute buffer coordinates
    const moveRow = xt.buffer.active.viewportY + pos.row
    const moveCol = pos.col
    if (moveRow < selAnchorRow || (moveRow === selAnchorRow && moveCol < selAnchorCol)) {
      xt.select(moveCol, moveRow, calcSelectionLength(moveCol, moveRow, selAnchorCol, selAnchorRow))
      term()!.selStartRow = moveRow
      term()!.selStartCol = moveCol
    } else {
      xt.select(
        selAnchorCol,
        selAnchorRow,
        calcSelectionLength(selAnchorCol, selAnchorRow, moveCol, moveRow)
      )
      term()!.selStartRow = selAnchorRow
      term()!.selStartCol = selAnchorCol
    }
    menuSelectedText.value = xt.getSelection() ?? ''
    const coords = selectionToPixelCoords()
    handleStartX.value = coords.start.x
    handleStartY.value = coords.start.y
    handleEndX.value = coords.end.x
    handleEndY.value = coords.end.y
  }

  function onHandleDragEnd(canceled = false) {
    stopAutoScroll()
    if (term()) term()!.inTouchSelection = false
    dragHandle = null
    const text = term()?.xterm?.getSelection() ?? ''
    if (!canceled && text) {
      // Dispatch synchronously — see onTouchEnd for why (avoids a keyboard-toolbar flash).
      deps.container()?.dispatchEvent(new CustomEvent('terminal-scroll', { bubbles: true }))
      void copyToClipboard(text).then(
        () => debugTouchSelect('copy:handle-drag-end', { success: true }),
        () => debugTouchSelect('copy:handle-drag-end', { success: false })
      )
    }
    menuSelectedText.value = text
    if (text) {
      menuX.value = handleEndX.value
      menuY.value = Math.min(handleEndY.value + 24, window.innerHeight - 8)
      menuVisible.value = true
    } else {
      handlesVisible.value = false
    }
  }

  return {
    handlesVisible,
    handleStartX,
    handleStartY,
    handleEndX,
    handleEndY,
    onTouchStart,
    onTouchMove,
    onTouchEnd,
    onTouchCancel,
    onHandleDrag,
    onHandleDragEnd,
    stopAutoScroll,
  }
}
