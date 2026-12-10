// --- Drag-and-drop helpers -------------------------------------------------
// TreeRows recurses, so the hover timer and the auto-scroll loop must live at
// module scope: the row being hovered can belong to a different recursion
// instance than the row being dragged.

const HOVER_EXPAND_MS = 600
const AUTOSCROLL_EDGE_PX = 24

let hoverExpandTimer: ReturnType<typeof setTimeout> | null = null
let hoverExpandRel: string | null = null
let dragCleanupInstalled = false

export function clearHoverExpand() {
  if (hoverExpandTimer) clearTimeout(hoverExpandTimer)
  hoverExpandTimer = null
  hoverExpandRel = null
}

/** Whether `rel` is the row currently armed for hover-expand. */
export function isHoverExpandTarget(rel: string): boolean {
  return hoverExpandRel === rel
}

export function scheduleHoverExpand(rel: string, isExpanded: boolean, expand: () => void) {
  if (isExpanded) {
    clearHoverExpand()
    return
  }
  if (hoverExpandRel === rel && hoverExpandTimer) return
  clearHoverExpand()
  hoverExpandRel = rel
  hoverExpandTimer = setTimeout(() => {
    hoverExpandTimer = null
    hoverExpandRel = null
    expand()
  }, HOVER_EXPAND_MS)
}

let autoScrollFrame: number | null = null
let autoScrollEl: HTMLElement | null = null
let autoScrollSpeed = 0

function findScrollContainer(el: HTMLElement): HTMLElement | null {
  const wrap = el.closest('.file-workspace-tree-wrap')
  if (wrap instanceof HTMLElement) return wrap
  let node = el.parentElement
  while (node) {
    const overflowY = getComputedStyle(node).overflowY
    if (/(auto|scroll)/.test(overflowY) && node.scrollHeight > node.clientHeight) return node
    node = node.parentElement
  }
  return null
}

export function stopAutoScroll() {
  if (autoScrollFrame !== null) cancelAnimationFrame(autoScrollFrame)
  autoScrollFrame = null
  autoScrollEl = null
  autoScrollSpeed = 0
}

function autoScrollTick() {
  autoScrollFrame = null
  if (!autoScrollEl) return
  autoScrollEl.scrollTop += autoScrollSpeed
  autoScrollFrame = requestAnimationFrame(autoScrollTick)
}

export function updateAutoScroll(clientY: number, sourceEl: HTMLElement) {
  const container = findScrollContainer(sourceEl)
  if (!container) {
    stopAutoScroll()
    return
  }
  const rect = container.getBoundingClientRect()
  let speed = 0
  if (clientY < rect.top + AUTOSCROLL_EDGE_PX) {
    speed = -Math.ceil((rect.top + AUTOSCROLL_EDGE_PX - clientY) / 4)
  } else if (clientY > rect.bottom - AUTOSCROLL_EDGE_PX) {
    speed = Math.ceil((clientY - (rect.bottom - AUTOSCROLL_EDGE_PX)) / 4)
  }
  if (!speed) {
    stopAutoScroll()
    return
  }
  autoScrollEl = container
  autoScrollSpeed = Math.max(-18, Math.min(18, speed))
  if (autoScrollFrame === null) autoScrollFrame = requestAnimationFrame(autoScrollTick)
}

export function installDragCleanup() {
  if (dragCleanupInstalled) return
  dragCleanupInstalled = true
  const cleanup = () => {
    clearHoverExpand()
    stopAutoScroll()
  }
  document.addEventListener('dragend', cleanup, true)
  document.addEventListener('drop', cleanup, true)
}

/** True when the drag event left the element it was bound to. */
export function leftElement(ev: DragEvent): boolean {
  const to = ev.relatedTarget as Node | null
  return !to || !(ev.currentTarget as HTMLElement).contains(to)
}
