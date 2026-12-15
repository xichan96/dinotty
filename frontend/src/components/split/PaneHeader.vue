<template>
  <div
    class="pane-header"
    :class="[
      direction ? `direction-${direction}` : '',
      { active: isActive, dragging: isDragging, 'has-close': allowClose },
    ]"
    @mousedown.prevent="onMouseDown"
    @touchstart.prevent="onTouchStart"
    @contextmenu.prevent.stop="onContextMenu"
  >
    <button
      v-if="allowClose"
      type="button"
      class="pane-close-btn"
      :title="t('split.closePane')"
      @mousedown.stop
      @touchstart.stop
      @click.stop="emit('close')"
    >
      <X :size="14" aria-hidden="true" />
    </button>
    <span class="pane-header-title">{{ title }}</span>
  </div>
  <ContextMenu
    :visible="menu.visible"
    :x="menu.x"
    :y="menu.y"
    :items="menuItems"
    @close="closeMenu"
  />
</template>

<script setup lang="ts">
import { computed, ref, onBeforeUnmount } from 'vue'
import { Copy, X } from 'lucide-vue-next'
import { useToast } from 'vue-toastification'
import type { DropPosition } from '../../types/pane'
import {
  usePaneDrag,
  type DropZone,
  type DropTargetKind,
} from '../../composables/layout/paneDragContext'
import { useI18n } from '../../composables/settings/useI18n'
import { copyToClipboard } from '../../utils/clipboard'
import { resolveResponsiveToastPosition } from '../../utils/toastPosition'
import ContextMenu, { type ContextMenuItem } from '../ui/ContextMenu.vue'

const props = defineProps<{
  paneId: string
  tabId: string
  title: string
  isActive: boolean
  direction?: 'horizontal' | 'vertical'
  allowClose?: boolean
  /** Release outside the window tears this pane off into its own window. */
  canDetach?: boolean
}>()

const emit = defineEmits<{
  close: []
  detach: []
  reorder: [sourcePaneId: string, targetPaneId: string, position: DropPosition]
  'drop-on-tab': [
    sourceTabId: string,
    sourcePaneId: string,
    dstTabId: string,
    position: DropPosition,
  ]
  'drop-extract': [sourceTabId: string, sourcePaneId: string, targetIndex: number]
}>()

const { t } = useI18n()
const toast = useToast()

const drag = usePaneDrag()

const menu = ref({ visible: false, x: 0, y: 0 })

const menuItems = computed<ContextMenuItem[]>(() => [
  {
    label: t('overview.copyPaneId'),
    icon: Copy,
    action: () => {
      void copyToClipboard(props.paneId)
      toast.success(t('overview.paneIdCopied'), { position: resolveResponsiveToastPosition() })
    },
  },
])

function onContextMenu(e: MouseEvent) {
  menu.value = { visible: true, x: e.clientX, y: e.clientY }
}

function closeMenu() {
  menu.value.visible = false
}

const isDragging = ref(false)

let overlay: HTMLDivElement | null = null
let currentTargetId: string | null = null
let currentZone: DropZone | null = null
let currentTargetKind: DropTargetKind | null = null
let dragStarted = false
let startX = 0
let startY = 0
let isTouchDrag = false
let detachEligible = false
let outsideTimer: number | null = null
const DRAG_THRESHOLD = 5
const HOVER_SWITCH_DELAY = 300
/** Some webviews drop the mouseup that lands outside the window; mirror
 *  `useTabDrag`'s fallback so the tear-off still completes. */
const OUTSIDE_RELEASE_MS = 600

let hoverTimer: number | null = null
let hoverTabId: string | null = null

function getPointerPos(e: MouseEvent | TouchEvent): { clientX: number; clientY: number } {
  if ('touches' in e) {
    const t = e.touches[0]
    return { clientX: t.clientX, clientY: t.clientY }
  }
  return { clientX: e.clientX, clientY: e.clientY }
}

function onMouseDown(e: MouseEvent) {
  if (e.button !== 0) return
  startDrag(e, false)
}

function onTouchStart(e: TouchEvent) {
  if (e.touches.length !== 1) return
  startDrag(e, true)
}

function startDrag(e: MouseEvent | TouchEvent, isTouch: boolean) {
  const pos = getPointerPos(e)
  startX = pos.clientX
  startY = pos.clientY
  dragStarted = false
  isTouchDrag = isTouch
  detachEligible = !isTouch && props.canDetach === true
  clearOutsideTimer()

  const moveEvent = isTouch ? 'touchmove' : 'mousemove'
  const endEvent = isTouch ? 'touchend' : 'mouseup'
  const cancelEvent = isTouch ? 'touchcancel' : 'pointercancel'

  window.addEventListener(
    moveEvent,
    onPointerMove as EventListener,
    { passive: !isTouch } as AddEventListenerOptions
  )
  window.addEventListener(endEvent, onPointerEnd)
  window.addEventListener(cancelEvent, onPointerEnd)
  if (!isTouch) {
    document.addEventListener('keydown', onKeydown, true)
    document.addEventListener('mouseleave', onMouseLeave)
    window.addEventListener('blur', onBlur)
    document.addEventListener('visibilitychange', onVisibilityChange)
  }
}

function onKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape' && dragStarted) {
    // Cancel drag: cleanup without emitting events
    cancelDrag()
  }
}

function onMouseLeave(_e: MouseEvent) {
  if (!dragStarted) return
  if (isTouchDrag || !detachEligible) {
    // When pointer leaves the document during drag, cancel without emit
    cancelDrag()
    return
  }
  // Leaving the window with a pane that can detach arms the tear-off instead
  // of cancelling: the mouseup is often lost out there, so settle on a timer.
  drag.setOutsideWindow(true)
  clearOutsideTimer()
  outsideTimer = window.setTimeout(() => {
    outsideTimer = null
    if (!dragStarted) return
    emit('detach')
    cleanup()
  }, OUTSIDE_RELEASE_MS)
}

function clearOutsideTimer() {
  if (outsideTimer !== null) {
    window.clearTimeout(outsideTimer)
    outsideTimer = null
  }
}

function isOutsideViewport(pos: { clientX: number; clientY: number }): boolean {
  return (
    pos.clientX < 0 ||
    pos.clientY < 0 ||
    pos.clientX > window.innerWidth ||
    pos.clientY > window.innerHeight
  )
}

function onBlur() {
  if (dragStarted) {
    cancelDrag()
  }
}

function onVisibilityChange() {
  if (dragStarted && document.visibilityState === 'hidden') {
    cancelDrag()
  }
}

function cancelDrag() {
  // Reset target so onPointerEnd doesn't emit
  currentTargetId = null
  currentZone = null
  currentTargetKind = null
  drag.clearTarget()
  cleanup()
}

function ensureDragStarted() {
  if (dragStarted) return
  dragStarted = true
  isDragging.value = true

  // On touch, skip overlay to avoid blocking touch events
  if (!isTouchDrag) {
    overlay = document.createElement('div')
    overlay.style.cssText = 'position:fixed;inset:0;z-index:9999;cursor:grabbing;'
    document.body.appendChild(overlay)
  }

  drag.startDrag({ sourcePaneId: props.paneId, sourceTabId: props.tabId })
}

function clearHoverTimer() {
  if (hoverTimer !== null) {
    window.clearTimeout(hoverTimer)
    hoverTimer = null
  }
  if (hoverTabId !== null) {
    drag.setHoverTab(null)
    hoverTabId = null
  }
}

function scheduleHoverSwitch(tabId: string) {
  if (tabId === hoverTabId) return
  clearHoverTimer()
  hoverTabId = tabId
  drag.setHoverTab(tabId)
  hoverTimer = window.setTimeout(() => {
    // Emit a synthetic focus event to switch the active tab.
    // TabBar listens for this via a global event or we can dispatch directly.
    window.dispatchEvent(new CustomEvent('pane-drag-hover-switch', { detail: { tabId } }))
  }, HOVER_SWITCH_DELAY)
}

function onPointerMove(e: MouseEvent | TouchEvent) {
  // Self-heal: if the button was released but mouseup was lost, cancel on the next move.
  if (!isTouchDrag && 'buttons' in e && (e as MouseEvent).buttons === 0) {
    cancelDrag()
    return
  }
  const pos = getPointerPos(e)
  if (!isTouchDrag) {
    if (detachEligible && isOutsideViewport(pos)) {
      drag.setOutsideWindow(true)
    } else {
      clearOutsideTimer()
      drag.setOutsideWindow(false)
    }
  }
  if (!dragStarted) {
    if (
      Math.abs(pos.clientX - startX) < DRAG_THRESHOLD &&
      Math.abs(pos.clientY - startY) < DRAG_THRESHOLD
    ) {
      return
    }
    ensureDragStarted()
  }

  const elements = document.elementsFromPoint(pos.clientX, pos.clientY)

  // 1. Try pane target (same tab)
  let paneTarget: HTMLElement | null = null
  let tabLabelTarget: HTMLElement | null = null
  let tabBarBlank = false

  for (const el of elements) {
    const htmlEl = el as HTMLElement
    if (htmlEl === overlay) continue

    if (!paneTarget) {
      const leaf = htmlEl.closest('.split-leaf[data-pane-id]') as HTMLElement | null
      if (leaf) {
        const paneId = leaf.dataset.paneId
        if (paneId && paneId !== props.paneId) {
          paneTarget = leaf
        }
      }
    }

    if (!tabLabelTarget) {
      const tabEl = htmlEl.closest('.tab[data-tab-id]') as HTMLElement | null
      if (tabEl) {
        const tabId = tabEl.dataset.tabId
        // Skip the source tab's label (Mode B within same tab doesn't make sense)
        if (tabId && tabId !== props.tabId) {
          tabLabelTarget = tabEl
        }
      }
    }

    if (!tabBarBlank && !tabLabelTarget) {
      // Only treat the empty space inside #tabs-list as a tab-blank drop
      // target. Hovering over the + button or action buttons must NOT
      // trigger extract, since those are siblings of #tabs-list, not
      // children of the tabs row.
      const tabsList = htmlEl.closest('#tabs-list') as HTMLElement | null
      if (tabsList) {
        tabBarBlank = true
      }
    }
  }

  // Priority: pane > tab-label > tab-blank
  if (paneTarget) {
    clearHoverTimer()
    const targetId = paneTarget.dataset.paneId!
    const rect = paneTarget.getBoundingClientRect()
    const relX = (pos.clientX - rect.left) / rect.width
    const relY = (pos.clientY - rect.top) / rect.height

    let zone: DropPosition
    if (relY < 0.25) zone = 'top'
    else if (relY > 0.75) zone = 'bottom'
    else if (relX < 0.25) zone = 'left'
    else if (relX > 0.75) zone = 'right'
    else {
      const distTop = relY
      const distBottom = 1 - relY
      const distLeft = relX
      const distRight = 1 - relX
      const minDist = Math.min(distTop, distBottom, distLeft, distRight)
      if (minDist === distTop) zone = 'top'
      else if (minDist === distBottom) zone = 'bottom'
      else if (minDist === distLeft) zone = 'left'
      else zone = 'right'
    }

    currentTargetId = targetId
    currentZone = zone
    currentTargetKind = 'pane'
    drag.setTarget(targetId, zone, 'pane')
  } else if (tabLabelTarget) {
    // Schedule hover switch to that tab (300ms delay)
    const tabId = tabLabelTarget.dataset.tabId!
    scheduleHoverSwitch(tabId)

    // Determine position based on the cursor's offset along the tab strip's
    // own axis: X for a horizontal bar, Y once the tabs are stacked.
    const rect = tabLabelTarget.getBoundingClientRect()
    const vertical = !!tabLabelTarget.closest('#tabs-list.is-vertical')
    const rel = vertical
      ? (pos.clientY - rect.top) / rect.height
      : (pos.clientX - rect.left) / rect.width
    const zone: DropPosition = rel < 0.5 ? 'left' : 'right'

    currentTargetId = tabId
    currentZone = zone
    currentTargetKind = 'tab-label'
    drag.setTarget(tabId, zone, 'tab-label')
  } else if (tabBarBlank) {
    clearHoverTimer()
    currentTargetId = 'tab-bar-blank'
    currentZone = 'center'
    currentTargetKind = 'tab-blank'
    drag.setTarget('tab-bar-blank', 'center', 'tab-blank')
  } else {
    clearHoverTimer()
    currentTargetId = null
    currentZone = null
    currentTargetKind = null
    drag.clearTarget()
  }
}

function onPointerEnd(e: MouseEvent | TouchEvent) {
  // Released outside the window: tear the pane off instead of reordering or
  // extracting it inside the main window.
  if (dragStarted && detachEligible && !isTouchDrag && isOutsideViewport(getPointerPos(e))) {
    emit('detach')
    cleanup()
    return
  }

  if (dragStarted) {
    if (currentTargetId && currentZone && currentTargetKind) {
      if (currentTargetKind === 'pane') {
        emit('reorder', props.paneId, currentTargetId, currentZone as DropPosition)
      } else if (currentTargetKind === 'tab-label' && currentTargetId !== 'tab-bar-blank') {
        emit('drop-on-tab', props.tabId, props.paneId, currentTargetId, currentZone as DropPosition)
      } else if (currentTargetKind === 'tab-blank') {
        // Extract: compute target index (end of tab bar for now)
        emit('drop-extract', props.tabId, props.paneId, -1)
      }
    }
  }

  cleanup()
}

function cleanup() {
  clearHoverTimer()
  clearOutsideTimer()
  isDragging.value = false
  dragStarted = false
  detachEligible = false
  currentTargetId = null
  currentZone = null
  currentTargetKind = null

  overlay?.remove()
  overlay = null

  drag.endDrag()

  window.removeEventListener('mousemove', onPointerMove as EventListener)
  window.removeEventListener('mouseup', onPointerEnd)
  window.removeEventListener('touchmove', onPointerMove as EventListener)
  window.removeEventListener('touchend', onPointerEnd)
  window.removeEventListener('pointercancel', onPointerEnd)
  window.removeEventListener('touchcancel', onPointerEnd)
  document.removeEventListener('keydown', onKeydown, true)
  document.removeEventListener('mouseleave', onMouseLeave)
  window.removeEventListener('blur', onBlur)
  document.removeEventListener('visibilitychange', onVisibilityChange)
}

onBeforeUnmount(() => {
  cleanup()
})
</script>

<style scoped>
.pane-header {
  display: flex;
  align-items: center;
  height: 26px;
  padding: 0 8px;
  background: var(--bg-secondary, var(--bg-surface));
  border-bottom: 1px solid var(--border-color, var(--border));
  cursor: grab;
  user-select: none;
  flex-shrink: 0;
  position: relative;
  transition: background 0.15s;
}

.pane-header.direction-vertical {
  padding: 8px 8px;
  height: auto;
}

.pane-header.has-close {
  padding-left: 28px;
}

.pane-close-btn {
  position: absolute;
  top: 50%;
  left: 4px;
  z-index: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  width: 20px;
  height: 20px;
  padding: 0;
  border: none;
  border-radius: 4px;
  background: transparent;
  color: var(--text-secondary, #888);
  cursor: pointer;
  opacity: 0;
  transform: translateY(-50%);
  transition:
    opacity 0.15s,
    background 0.15s,
    color 0.15s;
}

.pane-close-btn:focus-visible {
  opacity: 1;
}

.pane-close-btn:hover {
  background: var(--hover-bg, var(--bg-hover));
  color: var(--text-primary, var(--fg-bright));
}

.pane-close-btn svg {
  display: block;
}

.pane-header:active {
  cursor: grabbing;
}

.pane-header.active {
  background: var(--bg-tertiary, var(--bg-hover));
}

.pane-header.dragging {
  opacity: 0.5;
}

.pane-header-title {
  font-size: 11px;
  color: var(--text-secondary, #aaa);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.pane-header.active .pane-header-title {
  color: var(--text-primary, #fff);
}
</style>
