<template>
  <div
    v-if="mobile"
    class="outline-scrim"
    :class="{ show: open }"
    aria-hidden="true"
    @click="emit('close')"
  ></div>

  <aside
    :id="panelId"
    ref="panelEl"
    class="outline-panel"
    :class="{ open, mobile, resizing, swiping }"
    :aria-hidden="open ? 'false' : 'true'"
    :inert="!open"
    :aria-label="t('outline.title')"
    :style="{ '--panel-w': `${width}px`, '--panel-drag': `${swipeOffset}px` }"
  >
    <div
      class="resize-handle"
      :title="t('outline.resizeHint')"
      @pointerdown="onResizeStart"
      @dblclick="resetWidth"
    ></div>
    <div
      class="panel-grip"
      aria-hidden="true"
      @pointerdown="onSwipeStart"
      @pointermove="onSwipeMove"
      @pointerup="onSwipeEnd"
      @pointercancel="onSwipeEnd"
    ></div>

    <header
      class="panel-head"
      @pointerdown="onSwipeStart"
      @pointermove="onSwipeMove"
      @pointerup="onSwipeEnd"
      @pointercancel="onSwipeEnd"
    >
      <span class="panel-title">
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="1.75"
          stroke-linecap="round"
          stroke-linejoin="round"
        >
          <path d="M8 6h13M8 12h13M8 18h13" />
          <path d="M3 6h.01M3 12h.01M3 18h.01" />
        </svg>
        {{ t('outline.title') }}
      </span>
      <span class="count-pill">{{ countLabel }}</span>
      <span class="panel-spacer"></span>
      <button
        type="button"
        class="icon-btn"
        :title="t('outline.expandAll')"
        :aria-label="t('outline.expandAll')"
        @click="expandAll"
      >
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="1.75"
          stroke-linecap="round"
          stroke-linejoin="round"
        >
          <path d="m7 6 5-4 5 4M7 18l5 4 5-4M12 2v20" />
        </svg>
      </button>
      <button
        type="button"
        class="icon-btn"
        :title="t('outline.collapseAll')"
        :aria-label="t('outline.collapseAll')"
        @click="collapseAll"
      >
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="1.75"
          stroke-linecap="round"
          stroke-linejoin="round"
        >
          <path d="m7 9 5 4 5-4M7 15l5-4 5 4M12 2v20" />
        </svg>
      </button>
      <button
        type="button"
        class="icon-btn panel-close"
        :title="t('outline.close')"
        :aria-label="t('outline.close')"
        @click="emit('close')"
      >
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="2"
          stroke-linecap="round"
        >
          <path d="M18 6 6 18M6 6l12 12" />
        </svg>
      </button>
    </header>

    <div class="panel-meta">
      <span class="file-glyph">
        <FileGlyph v-if="filePath" :path="filePath" :size="12" />
        <template v-else>·</template>
      </span>
      <span class="file-name" :title="filePath">{{ fileName }}</span>
      <span class="type-pill">{{ typeLabel }}</span>
      <span
        v-if="source.provider === 'monaco'"
        class="source-pill monaco"
        :title="t('outline.monacoHint')"
      >
        {{ t('outline.monaco') }}
      </span>
      <span
        v-else-if="source.provider === 'regex'"
        class="source-pill"
        :title="t('outline.regexHint')"
      >
        {{ t('outline.regex') }}
      </span>
    </div>

    <div class="search-wrap">
      <svg
        class="search-icon"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        stroke-width="1.75"
        stroke-linecap="round"
        stroke-linejoin="round"
      >
        <circle cx="11" cy="11" r="7" />
        <path d="m21 21-4.3-4.3" />
      </svg>
      <input
        ref="filterEl"
        v-model="query"
        type="text"
        :placeholder="placeholder"
        :aria-label="t('outline.filterAria')"
        autocomplete="off"
        spellcheck="false"
      />
      <button
        v-if="query"
        type="button"
        class="search-clear"
        :title="t('outline.clearFilter')"
        :aria-label="t('outline.clearFilter')"
        @click="clearFilter"
      >
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="2"
          stroke-linecap="round"
        >
          <path d="M18 6 6 18M6 6l12 12" />
        </svg>
      </button>
    </div>

    <div ref="scrollEl" class="outline-scroll" @scroll.passive="onScroll">
      <div v-if="source.status === 'error'" class="panel-empty">
        <span class="empty-icon warn">
          <svg
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.75"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <path
              d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z"
            />
            <path d="M12 9v4M12 17h.01" />
          </svg>
        </span>
        <span class="empty-title">{{ t('outline.parseError') }}</span>
        <span class="empty-desc">{{ t('outline.parseErrorDesc') }}</span>
        <span v-if="errorDetail" class="empty-detail">{{ errorDetail }}</span>
        <button type="button" class="empty-action" @click="emit('retry')">
          {{ t('outline.retry') }}
        </button>
      </div>

      <div v-else-if="source.status === 'empty'" class="panel-empty">
        <span class="empty-icon">
          <svg
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.75"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <path d="M8 6h13M8 12h9M8 18h5" />
            <path d="m17 15 5 5M22 15l-5 5" />
          </svg>
        </span>
        <span class="empty-title">{{ emptyTitle }}</span>
        <span class="empty-desc">{{ emptyDesc }}</span>
        <button type="button" class="empty-action" @click="emit('retry')">
          {{ t('outline.rescan') }}
        </button>
      </div>

      <div v-else-if="source.loading && rows.length === 0" class="panel-empty">
        <span class="empty-desc">{{ t('outline.loading') }}</span>
      </div>

      <div v-else-if="noMatches" class="panel-empty">
        <span class="empty-icon">
          <svg
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.75"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <circle cx="11" cy="11" r="7" />
            <path d="m21 21-4.3-4.3" />
          </svg>
        </span>
        <span class="empty-title">{{ t('outline.noMatches') }}</span>
        <span class="empty-desc">{{ t('outline.noMatchesDesc', { query: needle }) }}</span>
        <button type="button" class="empty-action" @click="clearFilter">
          {{ t('outline.clearFilter') }}
        </button>
      </div>

      <div v-else class="outline-tree" role="tree" :aria-label="t('outline.treeLabel')">
        <div
          v-if="virtualized && topPad > 0"
          class="outline-vpad"
          :style="{ height: `${topPad}px` }"
          aria-hidden="true"
        ></div>
        <div
          v-for="row in visibleRows"
          :key="row.item.id"
          class="outline-row"
          :class="{ active: row.item.id === activeId }"
          role="treeitem"
          :aria-level="row.depth + 1"
          :aria-expanded="hasChildren(row.item) ? isExpanded(row.item) : undefined"
          :data-outline-id="row.item.id"
          tabindex="0"
          @click="onRowClick(row.item)"
          @keydown.enter.prevent="onRowClick(row.item)"
          @keydown.space.prevent="onRowClick(row.item)"
          @keydown.right.prevent="onKeyRight(row.item)"
          @keydown.left.prevent="onKeyLeft(row.item)"
        >
          <span v-if="row.depth > 0" class="guides" aria-hidden="true">
            <i v-for="guide in row.depth" :key="guide"></i>
          </span>
          <span
            v-if="hasChildren(row.item)"
            class="chev"
            :class="{ open: isExpanded(row.item) }"
            role="button"
            :aria-label="isExpanded(row.item) ? t('outline.collapse') : t('outline.expand')"
            @click.stop="toggle(row.item.id)"
            @keydown.enter.stop.prevent="toggle(row.item.id)"
            @keydown.space.stop.prevent="toggle(row.item.id)"
          >
            <svg
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
            >
              <path d="m9 18 6-6-6-6" />
            </svg>
          </span>
          <span v-else class="chev-spacer"></span>
          <span class="row-icon">
            <span :class="iconClass(row.item)">{{ iconText(row.item) }}</span>
          </span>
          <span class="row-label">
            <template v-for="(part, index) in labelSegments(row.item.label, needle)" :key="index">
              <mark v-if="part.match">{{ part.text }}</mark>
              <template v-else>{{ part.text }}</template>
            </template>
          </span>
          <span class="row-meta" :class="{ value: isStructuredMode(source.mode) }">{{
            metaFor(row.item, isStructuredMode(mode))
          }}</span>
        </div>
        <div
          v-if="virtualized && bottomPad > 0"
          class="outline-vpad"
          :style="{ height: `${bottomPad}px` }"
          aria-hidden="true"
        ></div>
      </div>
    </div>

    <footer class="panel-foot">
      <span class="panel-hint">{{ hint }}</span>
      <span v-if="!mobile" class="width-readout">{{ t('outline.width', { width }) }}</span>
    </footer>
  </aside>

  <button
    v-if="mobile && !open"
    type="button"
    class="outline-fab"
    :aria-label="t('outline.open')"
    :title="t('outline.open')"
    @click="emit('open')"
  >
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.75"
      stroke-linecap="round"
      stroke-linejoin="round"
    >
      <path d="M8 6h13M8 12h13M8 18h13" />
      <path d="M3 6h.01M3 12h.01M3 18h.01" />
    </svg>
  </button>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, toRef, watch } from 'vue'
import { useI18n } from '../../composables/settings/useI18n'
import FileGlyph from './FileGlyph.vue'
import {
  isStructuredMode,
  type OutlineItem,
  type OutlineMode,
  type OutlineSource,
} from '../../types/outline'
import {
  defaultExpandedIds,
  expandableIds,
  findOutlineEntry,
  outlineRows,
} from '../../utils/outlineTree'
import { shouldCloseOnSwipe } from '../../utils/outlineSwipe'
import { iconClass, iconText, labelSegments, metaFor } from '../../utils/outlinePresentation'
import { useOutlineWidth } from '../../composables/workspace/useOutlineWidth'
import {
  OUTLINE_ROW_HEIGHT,
  OUTLINE_ROW_HEIGHT_MOBILE,
  OUTLINE_VIRTUALIZE_THRESHOLD,
  virtualWindow,
} from '../../utils/outlineVirtual'

const props = withDefaults(
  defineProps<{
    open: boolean
    mobile: boolean
    source: OutlineSource
    mode: Exclude<OutlineMode, 'none'>
    activeId?: string
    filePath?: string
    languageLabel?: string
    panelId?: string
  }>(),
  {
    activeId: '',
    filePath: '',
    languageLabel: '',
    panelId: 'outline-panel',
  }
)

const emit = defineEmits<{
  close: []
  open: []
  reveal: [item: OutlineItem]
  retry: []
  'update:activeId': [id: string]
}>()

const { t } = useI18n()

const panelEl = ref<HTMLElement | null>(null)
const scrollEl = ref<HTMLElement | null>(null)
const filterEl = ref<HTMLInputElement | null>(null)
const query = ref('')
const {
  width,
  resizing,
  onResizeStart,
  resetWidth,
  attach: attachWidthDrag,
  detach: detachWidthDrag,
} = useOutlineWidth({ mobile: toRef(props, 'mobile'), panelEl })

const expanded = ref<Set<string>>(new Set())
let expansionReady = false

let scrollFrame: number | null = null
let resizeObserver: ResizeObserver | null = null
let swipeState: { pointerId: number; startY: number; startTime: number; dy: number } | null = null

const needle = computed(() => query.value.trim())
const stats = computed(() => outlineRows(props.source.items, expanded.value, query.value))
const rows = computed(() => stats.value.rows)

const scrollTop = ref(0)
const viewportHeight = ref(0)
const swipeOffset = ref(0)
const swiping = ref(false)

const virtualized = computed(() => rows.value.length > OUTLINE_VIRTUALIZE_THRESHOLD)
const rowHeight = computed(() => (props.mobile ? OUTLINE_ROW_HEIGHT_MOBILE : OUTLINE_ROW_HEIGHT))
const windowState = computed(() =>
  virtualWindow(rows.value.length, scrollTop.value, viewportHeight.value, rowHeight.value)
)
const visibleRows = computed(() => {
  if (!virtualized.value) return rows.value
  return rows.value.slice(windowState.value.start, windowState.value.end)
})
const topPad = computed(() => (virtualized.value ? windowState.value.topPad : 0))
const bottomPad = computed(() => (virtualized.value ? windowState.value.bottomPad : 0))

const noMatches = computed(
  () => props.source.status === 'ok' && needle.value.length > 0 && stats.value.matches === 0
)

const countLabel = computed(() => {
  if (props.source.status === 'error') return '!'
  if (props.source.status === 'empty') return '0'
  if (needle.value) return `${stats.value.matches}/${stats.value.total}`
  return String(stats.value.total)
})

const errorDetail = computed(() => {
  const line = props.source.errorLine
  const message = props.source.message ?? ''
  if (!line) return message
  return message ? t('outline.errorLine', { line, message }) : t('outline.errorLineOnly', { line })
})

const placeholder = computed(() => {
  if (props.mode === 'markdown') return t('outline.filterHeadings')
  if (isStructuredMode(props.mode)) return t('outline.filterKeys')
  return t('outline.filterSymbols')
})

const emptyTitle = computed(() => {
  if (props.mode === 'markdown') return t('outline.emptyHeadings')
  if (isStructuredMode(props.mode)) return t('outline.emptyKeys')
  return t('outline.emptySymbols')
})

const emptyDesc = computed(() => {
  if (props.mode === 'markdown') return t('outline.emptyHeadingsDesc')
  if (isStructuredMode(props.mode)) return t('outline.emptyKeysDesc')
  return t('outline.emptySymbolsDesc')
})

const fileName = computed(() => props.filePath.split('/').pop() || props.filePath)
const typeLabel = computed(() => {
  if (props.languageLabel) return props.languageLabel
  if (props.mode === 'markdown') return t('outline.typeMarkdown')
  if (props.mode === 'json') return t('outline.typeJson')
  if (props.mode === 'yaml') return t('outline.typeYaml')
  if (props.mode === 'toml') return t('outline.typeToml')
  return t('outline.typeCode')
})
const hint = computed(() => (props.mobile ? t('outline.closeHintMobile') : t('outline.closeHint')))

watch(
  () => props.filePath,
  () => {
    expansionReady = false
    expanded.value = new Set()
  },
  { immediate: true }
)

watch(
  () => props.source.items,
  (items) => {
    if (expansionReady || items.length === 0) return
    expansionReady = true
    expanded.value = defaultExpandedIds(items)
  },
  { immediate: true }
)

// Do not leave focus inside an aria-hidden/inert subtree; reset swipe state.
watch(
  () => props.open,
  (open) => {
    if (open) {
      void nextTick(syncScrollMetrics)
      return
    }
    swipeOffset.value = 0
    swiping.value = false
    swipeState = null
    const active = document.activeElement
    if (active instanceof HTMLElement && panelEl.value?.contains(active)) active.blur()
  }
)

// Rows, expansion and filtering all change the total height; re-measure after
// the DOM settles so the window never straddles a stale scroll position.
watch([rows, () => props.mobile], () => {
  void nextTick(syncScrollMetrics)
})

// A spy hit inside a manually collapsed branch must stay visible, and a
// virtualized row outside the window must be scrolled into view.
watch(
  () => props.activeId,
  (id) => {
    if (!id) return
    const entry = findOutlineEntry(props.source.items, id)
    if (entry && entry.parents.length > 0) {
      const missing = entry.parents.filter((parent) => !expanded.value.has(parent))
      if (missing.length > 0) {
        const next = new Set(expanded.value)
        for (const parent of missing) next.add(parent)
        expanded.value = next
      }
    }
    void ensureActiveRowVisible(id)
  }
)

function isExpanded(item: OutlineItem): boolean {
  return needle.value.length > 0 || expanded.value.has(item.id)
}

function hasChildren(item: OutlineItem): boolean {
  return !!item.children && item.children.length > 0
}

function toggle(id: string): void {
  const next = new Set(expanded.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  expanded.value = next
}

function expandAll(): void {
  expanded.value = new Set(expandableIds(props.source.items))
}

function collapseAll(): void {
  expanded.value = new Set()
}

function onKeyRight(item: OutlineItem): void {
  if (!hasChildren(item) || expanded.value.has(item.id)) return
  toggle(item.id)
}

function onKeyLeft(item: OutlineItem): void {
  if (!hasChildren(item) || !expanded.value.has(item.id)) return
  toggle(item.id)
}

function clearFilter(): void {
  query.value = ''
  filterEl.value?.focus()
}

function onRowClick(item: OutlineItem): void {
  emit('update:activeId', item.id)
  emit('reveal', item)
  void ensureRowVisible(item)
}

function syncScrollMetrics(): void {
  const element = scrollEl.value
  if (!element) return
  scrollTop.value = element.scrollTop
  viewportHeight.value = element.clientHeight
}

function measureViewport(): void {
  viewportHeight.value = scrollEl.value?.clientHeight ?? 0
}

function onScroll(): void {
  if (!virtualized.value || scrollFrame !== null) return
  scrollFrame = requestAnimationFrame(() => {
    scrollFrame = null
    if (scrollEl.value) scrollTop.value = scrollEl.value.scrollTop
  })
}

/** Move the scroll position so a row index is inside the rendered window. */
function scrollIndexIntoView(index: number): void {
  if (!virtualized.value || index < 0) return
  const element = scrollEl.value
  const height = viewportHeight.value || element?.clientHeight || 0
  const top = index * rowHeight.value
  const bottom = top + rowHeight.value
  const current = element?.scrollTop ?? scrollTop.value
  if (top >= current && bottom <= current + height) return
  if (element) element.scrollTop = top
  scrollTop.value = top
}

async function ensureRowVisible(item: OutlineItem): Promise<void> {
  const index = rows.value.findIndex((row) => row.item.id === item.id)
  scrollIndexIntoView(index)
  await nextTick()
  const target = Array.from(
    scrollEl.value?.querySelectorAll<HTMLElement>('[data-outline-id]') ?? []
  ).find((element) => element.dataset.outlineId === item.id)
  if (target && typeof target.scrollIntoView === 'function') {
    target.scrollIntoView({ block: 'nearest' })
  }
}

async function ensureActiveRowVisible(id: string): Promise<void> {
  await nextTick()
  const row = rows.value.find((entry) => entry.item.id === id)
  if (row) await ensureRowVisible(row.item)
}

/* ── Mobile swipe-to-close ─────────────────────────────────────────────── */

function isInteractiveTarget(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false
  return !!target.closest('button, input, a, [role="button"]')
}

function onSwipeStart(event: PointerEvent): void {
  if (!props.mobile || !props.open) return
  if (event.button !== 0 || isInteractiveTarget(event.target)) return
  swipeState = {
    pointerId: event.pointerId,
    startY: event.clientY,
    startTime: performance.now(),
    dy: 0,
  }
  swiping.value = true
  swipeOffset.value = 0
  event.preventDefault()
  try {
    ;(event.currentTarget as HTMLElement | null)?.setPointerCapture(event.pointerId)
  } catch {
    // Pointer capture is an optimization; the handlers still work without it.
  }
}

function onSwipeMove(event: PointerEvent): void {
  if (!swipeState || event.pointerId !== swipeState.pointerId) return
  const dy = Math.max(0, event.clientY - swipeState.startY)
  swipeState.dy = dy
  swipeOffset.value = dy
  if (dy > 0) event.preventDefault()
}

function onSwipeEnd(event: PointerEvent): void {
  if (!swipeState || event.pointerId !== swipeState.pointerId) return
  const state = swipeState
  swipeState = null
  swiping.value = false

  const surface = event.currentTarget as HTMLElement | null
  try {
    if (surface?.hasPointerCapture?.(event.pointerId)) {
      surface.releasePointerCapture(event.pointerId)
    }
  } catch {
    // Already released.
  }

  const elapsed = Math.max(1, performance.now() - state.startTime)
  if (shouldCloseOnSwipe(state.dy, state.dy / elapsed)) {
    // Keep the dragged offset until the `open` watcher resets it, so the
    // sheet animates out from where the finger left it.
    emit('close')
    return
  }
  swipeOffset.value = 0
}

function isTypingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false
  return target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable
}

function onKeydown(event: KeyboardEvent): void {
  if (!props.open) return
  if (event.key === 'Escape') {
    event.preventDefault()
    if (document.activeElement === filterEl.value) filterEl.value?.blur()
    emit('close')
    return
  }
  if (event.key === '/' && !isTypingTarget(event.target)) {
    event.preventDefault()
    filterEl.value?.focus()
    filterEl.value?.select()
  }
}

onMounted(() => {
  window.addEventListener('keydown', onKeydown)
  attachWidthDrag()
  window.addEventListener('resize', measureViewport)
  measureViewport()
  if (scrollEl.value && typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(measureViewport)
    resizeObserver.observe(scrollEl.value)
  }
})

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown)
  detachWidthDrag()
  window.removeEventListener('resize', measureViewport)
  resizeObserver?.disconnect()
  resizeObserver = null
  if (scrollFrame !== null) {
    cancelAnimationFrame(scrollFrame)
    scrollFrame = null
  }
})
</script>

<style scoped src="./OutlinePanel.css"></style>

<style>
body.outline-resizing,
body.outline-resizing * {
  cursor: col-resize !important;
  user-select: none !important;
}
</style>
