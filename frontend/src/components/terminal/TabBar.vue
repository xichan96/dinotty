<template>
  <div id="tab-bar" class="tab-bar" :class="placementClass">
    <!-- Mobile compact mode -->
    <template v-if="isMobile">
      <button class="mc-trigger" data-tour="mission-control" @click="$emit('open-overview')">
        <WorkspaceBadge
          v-if="showWsMonogram && activeWorkspaceColor"
          :abbr="activeWorkspaceAbbr"
          :color="activeWorkspaceColor"
          :size="16"
          card-bg-var="--tab-bg"
        />
        <LayoutDashboard v-else :size="16" />
      </button>
      <span class="current-tab-index">{{ currentTabIndex }}</span>
      <span
        v-if="showWsBadge && currentWorkspace"
        class="tab-ws-badge mobile"
        :title="currentWorkspace.name"
      >
        <span
          class="tab-ws-dot"
          :style="{ background: currentWorkspace.color ?? 'var(--accent, #8a8a8a)' }"
        ></span>
        <span v-if="currentWorkspace.remote" class="tab-ws-remote">
          <Server :size="9" />
        </span>
        <span v-if="currentWorkspace.abbr" class="tab-ws-abbr">{{ currentWorkspace.abbr }}</span>
      </span>
      <span class="current-tab-name">{{ currentTabTitle }}</span>
    </template>
    <!-- Desktop mode: full tab list -->
    <template v-else>
      <button
        class="mc-trigger desktop-mc"
        data-tour="mission-control"
        @click="$emit('open-overview')"
      >
        <WorkspaceBadge
          v-if="showWsMonogram && activeWorkspaceColor"
          :abbr="activeWorkspaceAbbr"
          :color="activeWorkspaceColor"
          :size="16"
          card-bg-var="--tab-bg"
        />
        <LayoutDashboard v-else :size="16" />
      </button>
      <div
        id="tabs-list"
        ref="tabsListRef"
        :class="{ 'fade-start': fadeStart, 'fade-end': fadeEnd, 'is-vertical': isVertical }"
      >
        <div
          v-for="tab in tabs"
          :key="tab.paneId"
          class="tab"
          :class="{
            active: tab.paneId === activePaneId,
            'drag-over': dragOverId === tab.paneId,
            recalled: feedback.state.recalledTabId === tab.paneId,
          }"
          :data-pane-id="tab.paneId"
          :data-tab-id="tab.paneId"
          @mousedown.prevent="onTabMouseDown($event, tab.paneId)"
          @touchstart="onTabTouchStart($event, tab.paneId)"
          @click="onTabClick($event, tab.paneId)"
          @touchend.prevent="onTabTouchEnd($event, tab.paneId)"
          @contextmenu.prevent="openTabCtx($event, tab)"
        >
          <span class="tab-index">{{ tab.index }}</span>
          <span
            v-if="showWsBadge && tab.workspace"
            class="tab-ws-badge"
            :title="tab.workspace.name"
          >
            <span
              class="tab-ws-dot"
              :style="{ background: tab.workspace.color ?? 'var(--accent, #8a8a8a)' }"
            ></span>
            <span v-if="tab.workspace.remote" class="tab-ws-remote">
              <Server :size="9" />
            </span>
            <span v-if="tab.workspace.abbr" class="tab-ws-abbr">{{ tab.workspace.abbr }}</span>
          </span>
          <Puzzle v-if="tab.type === 'plugin'" :size="12" class="tab-plugin-icon" />
          <Server v-else-if="tab.shellType === 'ssh'" :size="12" class="tab-ssh-icon" />
          <input
            v-if="editingPaneId === tab.paneId"
            :ref="setEditInput"
            :class="TAB_TITLE_INPUT_CLASS"
            :value="editValue"
            @input="editValue = ($event.target as HTMLInputElement).value"
            @blur="finishEdit(tab.paneId)"
            @keydown.enter="commitEdit(tab.paneId)"
            @keydown.escape.stop="cancelEdit"
            @mousedown.stop
            @click.stop
          />
          <span v-else class="tab-title" @dblclick="startEdit(tab)">{{ tab.title }}</span>
          <span
            v-if="indicators[tab.paneId]"
            class="tab-notif-dot"
            :class="'dot-' + indicators[tab.paneId]"
          ></span>
          <button
            v-if="editingPaneId !== tab.paneId"
            class="tab-close"
            @click.stop="$emit('close', tab.paneId)"
            @touchend.stop.prevent="$emit('close', tab.paneId)"
          >
            <X :size="10" />
          </button>
        </div>
      </div>
    </template>
    <div class="tab-bar-tools">
      <template v-for="itemId in toolbarOrder" :key="itemId">
        <slot v-if="itemId === 'broadcast'" name="toolbar-item" :item-id="itemId" />
        <div v-else-if="itemId === 'new_tab'" :ref="setNewMenuWrap" class="new-tab-split">
          <button
            id="tab-new-btn"
            data-tour="new-tab"
            :title="`${t('keybinding.newTab')} (${kbdNewTab})`"
            @click="newMenuOpen = !newMenuOpen"
            @touchend.prevent="newMenuOpen = !newMenuOpen"
          >
            <Terminal :size="16" />
          </button>
          <div
            v-if="newMenuOpen"
            class="new-menu-dropdown"
            :class="{ 'align-right': newMenuAlignRight, 'overflow-flip': newMenuOverflowFlip }"
          >
            <div
              class="new-menu-item"
              @click="emitAction('new-tab')"
              @touchend.prevent="emitAction('new-tab')"
            >
              <Terminal :size="14" class="new-menu-icon" />
              <span class="new-menu-label">{{ t('keybinding.newTab') }}</span>
              <kbd class="new-menu-kbd">{{ kbdNewTab }}</kbd>
            </div>
            <div class="new-menu-sep" />
            <div
              class="new-menu-item"
              @click="emitAction('split-h')"
              @touchend.prevent="emitAction('split-h')"
            >
              <Columns2 :size="14" class="new-menu-icon" />
              <span class="new-menu-label">{{ t('keybinding.splitHorizontal') }}</span>
              <kbd class="new-menu-kbd">{{ kbdSplitH }}</kbd>
            </div>
            <div
              class="new-menu-item"
              @click="emitAction('split-v')"
              @touchend.prevent="emitAction('split-v')"
            >
              <Rows2 :size="14" class="new-menu-icon" />
              <span class="new-menu-label">{{ t('keybinding.splitVertical') }}</span>
              <kbd class="new-menu-kbd">{{ kbdSplitV }}</kbd>
            </div>
            <template v-if="canBroadcast">
              <div class="new-menu-sep" />
              <div
                class="new-menu-item"
                @click="emitAction('broadcast')"
                @touchend.prevent="emitAction('broadcast')"
              >
                <Radio :size="14" class="new-menu-icon" />
                <span class="new-menu-label">{{ t('split.toggleBroadcast') }}</span>
                <kbd class="new-menu-kbd">{{ kbdBroadcast }}</kbd>
              </div>
              <div v-if="broadcastActive" class="new-menu-status">
                {{ t('split.broadcastActive') }}
              </div>
            </template>
            <div class="new-menu-sep" />
            <div
              class="new-menu-item"
              data-tour="newtab-ssh"
              @click="emitAction('ssh-connect')"
              @touchend.prevent="emitAction('ssh-connect')"
            >
              <Globe :size="14" class="new-menu-icon" />
              <span class="new-menu-label">{{ t('palette.sshConnect') }}</span>
              <kbd class="new-menu-kbd">{{ kbdSshConnect }}</kbd>
            </div>
            <div class="new-menu-sep" />
            <div
              class="new-menu-item"
              @click="$emit('apply-template')"
              @touchend.prevent="$emit('apply-template')"
            >
              <LayoutTemplate :size="14" class="new-menu-icon" />
              <span class="new-menu-label">{{ t('palette.fromTemplate') }}</span>
              <kbd class="new-menu-kbd">{{ kbdApplyTemplate }}</kbd>
            </div>
          </div>
        </div>
        <div v-else-if="itemId === 'plugins'" :ref="setPluginWrap" class="tab-bar-plugin-wrap">
          <button
            type="button"
            class="tab-bar-icon-btn"
            data-tour="plugins-menu"
            :title="t('settings.previewToolbar.plugins')"
            @click="pluginMenuOpen = !pluginMenuOpen"
            @touchend.prevent="pluginMenuOpen = !pluginMenuOpen"
          >
            <Puzzle :size="16" />
          </button>
          <div
            v-if="pluginMenuOpen"
            class="plugin-dropdown"
            :class="{ 'overflow-flip': pluginMenuOverflowFlip }"
          >
            <!-- The market is a host page, not an installed plugin, so it is a
                 fixed first item and keeps the button useful with zero plugins. -->
            <div
              class="plugin-dropdown-item plugin-dropdown-market"
              data-tour="plugin-market"
              @click="openMarket"
              @touchend.prevent="openMarket"
            >
              <Store :size="13" class="plugin-dropdown-market-icon" />
              <span class="plugin-dropdown-name">{{ t('settings.plugins.market') }}</span>
            </div>
            <div v-if="toolbarPlugins.length === 0" class="plugin-dropdown-empty">
              {{ t('settings.plugins.none') }}
            </div>
            <template v-for="group in toolbarPluginGroups" :key="group.category">
              <div v-if="group.items.length > 0" class="plugin-dropdown-group">
                <div class="plugin-dropdown-group-title">{{ group.label }}</div>
                <div
                  v-for="p in group.items"
                  :key="p.id"
                  class="plugin-dropdown-item"
                  @click="openPlugin(p.id)"
                  @touchend.prevent="openPlugin(p.id)"
                >
                  <span class="plugin-dropdown-name">
                    <component
                      :is="resolvePluginIcon(p.icon)"
                      v-if="resolvePluginIcon(p.icon)"
                      :size="13"
                      class="plugin-dropdown-inline-icon"
                    />
                    {{ p.name }}
                  </span>
                  <span v-if="p.description" class="plugin-dropdown-desc">{{ p.description }}</span>
                </div>
              </div>
            </template>
          </div>
        </div>
        <slot v-else name="toolbar-item" :item-id="itemId" />
      </template>
      <slot name="more"></slot>
    </div>
    <div
      v-if="isVertical"
      class="tab-sidebar-resizer"
      :class="{ 'is-dragging': resizing }"
      role="separator"
      aria-orientation="vertical"
      :title="t('settings.tabPlacement.resizeHint')"
      @mousedown.prevent="onResizeMouseDown"
      @touchstart.prevent="onResizeTouchStart"
      @dblclick="resetSidebarWidth"
    ></div>
  </div>
  <ContextMenu
    :visible="ctxVisible"
    :x="ctxX"
    :y="ctxY"
    :items="ctxItems"
    @close="ctxVisible = false"
  />
</template>

<script setup lang="ts">
import { ref, computed, watch, onMounted, onBeforeUnmount, nextTick, inject } from 'vue'
import {
  X,
  Terminal,
  Puzzle,
  Columns2,
  Rows2,
  Radio,
  LayoutDashboard,
  Globe,
  Server,
  Pencil,
  Layers,
  ArrowLeftToLine,
  ArrowRightToLine,
  Square,
  Save,
  LayoutTemplate,
  ClipboardCopy,
  Copy,
  ExternalLink,
  Store,
} from 'lucide-vue-next'
import { useI18n } from '../../composables/settings/useI18n'
import { useKeybindings } from '../../composables/settings/useKeybindings'
import { useSettingsStore } from '../../stores'
import { resolveWorkspaceBadgeMode } from '../../composables/workspace/useWorkspaceBadgeMode'
import { uiConfirm } from '../../composables/ui/useConfirm'
import { usePaneDrag } from '../../composables/layout/paneDragContext'
import { useDetachedWindowFeedback } from '../../composables/layout/detachedWindowFeedback'
import WorkspaceBadge from '../WorkspaceBadge.vue'
import ContextMenu from '../ui/ContextMenu.vue'
import type { ContextMenuItem } from '../ui/ContextMenu.vue'
import { useTabDrag } from '../../composables/layout/useTabDrag'
import { useTabPlacement } from '../../composables/layout/useTabPlacement'
import { useSidebarResize } from '../../composables/layout/useSidebarResize'
import { sideMenuOverflows as sideMenuWouldOverflow } from '../../utils/tabBarSideMenu'
import { useTabRename } from '../../composables/layout/useTabRename'
import {
  useTabBarMenuState,
  NEW_MENU_WIDTH,
  PLUGIN_MENU_WIDTH,
} from '../../composables/layout/useTabBarMenuState'
import { buildTabContextItems } from '../../utils/tabContextItems'
import { HIDDEN_TOOLBAR_PLUGIN_IDS, PLUGIN_MARKET_ID } from '../../utils/systemPluginIds'
import { resolvePluginIcon } from '../../utils/pluginIcons'
import { copyToClipboard } from '../../utils/clipboard'
import { isTauri } from '../../composables/app/useTransport'
import { useToast } from 'vue-toastification'
import { resolveResponsiveToastPosition } from '../../utils/toastPosition'
import { singleElRef } from '../../utils/singleElRef'
import type { PreviewToolbarId } from '../../utils/previewToolbar'
import { FOCUS_ACTIVE_KEY } from '../../composables/ui/useFocusActive'
import { TAB_TITLE_INPUT_CLASS } from '../../utils/renameFocusGuard'

const { t } = useI18n()
const { getBinding, formatBinding } = useKeybindings()
const settingsStore = useSettingsStore()
const toast = useToast()
const kbdNewTab = formatBinding(getBinding('newTab')).join('')
const kbdSplitH = formatBinding(getBinding('splitHorizontal')).join('')
const kbdSplitV = formatBinding(getBinding('splitVertical')).join('')
const kbdBroadcast = formatBinding(getBinding('toggleBroadcast')).join('')
const kbdSshConnect = formatBinding(getBinding('sshConnect')).join('')
const kbdApplyTemplate = formatBinding(getBinding('applyTemplate')).join('')

export interface TabInfo {
  paneId: string
  title: string
  index: number
  type: 'terminal' | 'plugin'
  shellType?: string // "ssh" for SSH tabs
  /** Terminal-typed tabs may still hold only plugin/files/web leaves. */
  hasTerminalLeaf?: boolean
  /** True when the tab has exactly one pane (tab_id === pane_id ambiguous). */
  singlePane?: boolean
  /** Pane id when `singlePane`, so users can copy either tab id or pane id. */
  singlePaneId?: string
  workspace?: {
    id: string
    abbr?: string
    name: string
    color?: string
    remote?: boolean
  }
}

export interface PluginInfo {
  id: string
  name: string
  description?: string
  icon?: string
  state: string
  category?: string
  showInToolbar?: boolean
}

const props = withDefaults(
  defineProps<{
    tabs: TabInfo[]
    activePaneId: string | null
    indicators?: Record<string, string>
    plugins?: PluginInfo[]
    canBroadcast?: boolean
    broadcastActive?: boolean
    isMobile?: boolean
    currentTabTitle?: string
    currentTabIndex?: number
    activeWorkspaceAbbr?: string
    activeWorkspaceColor?: string
    toolbarOrder?: PreviewToolbarId[]
  }>(),
  {
    indicators: () => ({}),
    plugins: () => [],
    canBroadcast: false,
    broadcastActive: false,
    isMobile: false,
    currentTabTitle: '',
    currentTabIndex: 0,
    activeWorkspaceAbbr: '',
    activeWorkspaceColor: undefined,
    toolbarOrder: () => [],
  }
)

// The two `toolbar-item` slot branches narrow `itemId` differently, so the
// inferred slot type would drop 'broadcast'; declare it explicitly instead.
defineSlots<{
  'toolbar-item'?: (props: { itemId: PreviewToolbarId }) => unknown
  more?: () => unknown
}>()

const wsBadgeMode = computed(() =>
  resolveWorkspaceBadgeMode(settingsStore.settings.workspace_badge_mode, props.isMobile)
)
const showWsBadge = computed(() => wsBadgeMode.value.showTabBadge)
const showWsMonogram = computed(() => wsBadgeMode.value.showMonogram)

const PLUGIN_CATEGORY_ORDER = ['system', 'dev', 'ai', 'files', 'network', 'other'] as const
const toolbarPlugins = computed(() => {
  const hidden = settingsStore.settings.plugin_prefs?.hidden_toolbar ?? []
  return props.plugins
    .filter((p) => p.showInToolbar !== false)
    .filter((p) => !hidden.includes(p.id))
    .filter((p) => !HIDDEN_TOOLBAR_PLUGIN_IDS.includes(p.id))
    .sort((a, b) => a.name.localeCompare(b.name))
})
const toolbarPluginGroups = computed(() => {
  const groups = new Map<string, PluginInfo[]>()
  for (const p of toolbarPlugins.value) {
    const cat =
      p.category && PLUGIN_CATEGORY_ORDER.includes(p.category as any) ? p.category : 'other'
    if (!groups.has(cat)) groups.set(cat, [])
    groups.get(cat)!.push(p)
  }
  return PLUGIN_CATEGORY_ORDER.map((category) => ({
    category,
    label: t(`plugin.category.${category}`),
    items: groups.get(category) ?? [],
  }))
})

const currentWorkspace = computed(() => {
  const tab = props.tabs.find((t) => t.paneId === props.activePaneId)
  return tab?.workspace
})

const emit = defineEmits<{
  activate: [paneId: string]
  close: [paneId: string]
  action: [type: 'new-tab' | 'split-h' | 'split-v' | 'broadcast' | 'ssh-connect']
  reorder: [fromId: string, toId: string]
  'merge-tab-into-pane': [
    srcTabId: string,
    targetPaneId: string,
    direction: 'left' | 'right' | 'top' | 'bottom',
  ]
  'open-plugin': [pluginId: string, title?: string]
  rename: [paneId: string, title: string]
  'detach-to-window': [paneId: string]
  'open-overview': []
  'close-tabs': [paneIds: string[]]
  'save-as-template': [tabId: string]
  'apply-template': []
}>()

const tabsListRef = ref<HTMLElement | null>(null)
const fadeStart = ref(false)
const fadeEnd = ref(false)
const ctxVisible = ref(false)
const ctxX = ref(0)
const ctxY = ref(0)
const ctxItems = ref<ContextMenuItem[]>([])

// ── Placement (device-scoped) ────────────────────────────────
const placementState = useTabPlacement()
const isVertical = placementState.isVertical
const placementClass = computed(() => [
  `placement-${placementState.mode.value}`,
  { 'is-vertical': isVertical.value },
])

function updateFades() {
  const tabsList = tabsListRef.value
  if (!tabsList) return

  const [offset, total, viewport] = isVertical.value
    ? [tabsList.scrollTop, tabsList.scrollHeight, tabsList.clientHeight]
    : [tabsList.scrollLeft, tabsList.scrollWidth, tabsList.clientWidth]
  fadeStart.value = offset > 1
  fadeEnd.value = offset + viewport < total - 1
}

function onTabsWheel(e: WheelEvent) {
  const tabsList = tabsListRef.value
  if (!tabsList) return
  const vertical = isVertical.value
  // Vertical mode already scrolls natively on the wheel axis; only the
  // horizontal bar needs the cross-axis remap.
  if (vertical) {
    updateFades()
    return
  }
  if (tabsList.scrollWidth <= tabsList.clientWidth) return
  let deltaX = e.deltaX
  let deltaY = e.deltaY
  if (e.deltaMode === 1) {
    deltaX *= 16
    deltaY *= 16
  } else if (e.deltaMode === 2) {
    deltaX *= tabsList.clientWidth
    deltaY *= tabsList.clientWidth
  }
  const delta = Math.abs(deltaX) > Math.abs(deltaY) ? deltaX : deltaY
  if (delta === 0) return
  e.preventDefault()
  tabsList.scrollLeft += delta
  updateFades()
}

watch(
  () => props.tabs.length,
  () => {
    nextTick(updateFades)
  }
)

// Switching the axis changes which scroll metrics matter, and the browser
// keeps the old scroll offset on the now-unused axis.
watch(isVertical, () => {
  nextTick(() => {
    const tabsList = tabsListRef.value
    if (tabsList) {
      tabsList.scrollLeft = 0
      tabsList.scrollTop = 0
    }
    updateFades()
  })
})

watch(
  tabsListRef,
  (tabsList, previousTabsList) => {
    previousTabsList?.removeEventListener('scroll', updateFades)
    previousTabsList?.removeEventListener('wheel', onTabsWheel)
    tabsList?.addEventListener('scroll', updateFades, { passive: true })
    tabsList?.addEventListener('wheel', onTabsWheel, { passive: false })
    nextTick(updateFades)
  },
  { immediate: true }
)

onMounted(() => {
  window.addEventListener('resize', updateFades)
})

function findTabElement(paneId: string): HTMLElement | undefined {
  return Array.from(
    tabsListRef.value?.querySelectorAll<HTMLElement>('.tab[data-pane-id]') ?? []
  ).find((tab) => tab.dataset.paneId === paneId)
}

function hasTab(paneId: string): boolean {
  return !!findTabElement(paneId)
}

const {
  editingPaneId,
  editValue,
  setEditInput,
  startEdit,
  finishEdit,
  finishEditIfAny,
  commitEdit,
  cancelEdit,
} = useTabRename({
  emitRename: (paneId, title) => emit('rename', paneId, title),
  focusAfterEdit: () => focusActiveAfterEdit(),
  addOutsideMouseDown: (handler) => document.addEventListener('mousedown', handler),
  removeOutsideMouseDown: (handler) => document.removeEventListener('mousedown', handler),
  outsideMouseDown: onDocMouseDown,
})

const focusActive = inject(FOCUS_ACTIVE_KEY, undefined)

function onDocMouseDown(e: MouseEvent) {
  const el = e.target as HTMLElement
  if (!el.closest(`.${TAB_TITLE_INPUT_CLASS}`)) {
    finishEditIfAny()
  }
}

/** The editor is unmounted by commit/cancel, so focus falls to <body>; hand it
 *  back to the active pane. Only explicit Enter/Escape use this. */
function focusActiveAfterEdit() {
  nextTick(() => focusActive?.())
}

function openTabCtx(e: MouseEvent, tab: TabInfo) {
  ctxX.value = e.clientX
  ctxY.value = e.clientY
  const idx = props.tabs.findIndex((t) => t.paneId === tab.paneId)
  const workspaceTabs = props.tabs.filter((t) => t.type !== 'plugin')
  const leftTabs = props.tabs.slice(0, idx).filter((t) => t.type !== 'plugin')
  const rightTabs = props.tabs.slice(idx + 1).filter((t) => t.type !== 'plugin')
  const closeWorkspaceLabel = t('overview.closeWorkspaceTabs')
  const closeLeftLabel = t('overview.closeTabsLeft')
  const closeRightLabel = t('overview.closeTabsRight')

  async function confirmCloseTabs(label: string, targets: TabInfo[]) {
    const ok = await uiConfirm(
      t('overview.confirmCloseTabs').replace('{count}', String(targets.length)),
      {
        title: label,
        confirmText: t('overview.closeTabsConfirm'),
        cancelText: t('filePreview.cancel'),
      }
    )
    if (!ok) return
    emit(
      'close-tabs',
      targets.map((x) => x.paneId)
    )
  }

  function currentSideTabs(side: 'left' | 'right'): TabInfo[] | null {
    const currentTabs = props.tabs
    const currentIdx = currentTabs.findIndex((t) => t.paneId === tab.paneId)
    if (currentIdx === -1) return null
    const sideTabs =
      side === 'left' ? currentTabs.slice(0, currentIdx) : currentTabs.slice(currentIdx + 1)
    return sideTabs.filter((t) => t.type !== 'plugin')
  }

  // Detached windows are a desktop-only concept. Any layout-based tab can move
  // into its own window: the detached entry renders the same SplitContainer, so
  // plugin/files/web leaves work without a PTY (they just have no terminal WS).
  const canDetach = tab.type === 'terminal' && isTauri() && !props.isMobile

  ctxItems.value = buildTabContextItems({
    tab,
    tabs: props.tabs,
    t,
    toast,
    startEdit,
    labels: { workspace: closeWorkspaceLabel, left: closeLeftLabel, right: closeRightLabel },
    disabled: {
      workspace: workspaceTabs.length === 0,
      left: leftTabs.length === 0,
      right: rightTabs.length === 0,
    },
    canDetach: tab.type === 'terminal' && isTauri() && !props.isMobile,
    confirmClose: (label, targets) => void confirmCloseTabs(label, targets),
    sideTabs: (side) => currentSideTabs(side),
    emitDetach: (paneId) => emit('detach-to-window', paneId),
    emitCloseTabs: (ids) => emit('close-tabs', ids),
    emitSaveTemplate: (paneId) => emit('save-as-template', paneId),
    emitClose: (paneId) => emit('close', paneId),
  }) as ContextMenuItem[]
  ctxVisible.value = true
}

const {
  pluginMenuOpen,
  pluginWrapRef,
  setPluginWrap,
  newMenuOpen,
  newMenuAlignRight,
  newMenuWrapRef,
  setNewMenuWrap,
  newMenuOverflowFlip,
  pluginMenuOverflowFlip,
} = useTabBarMenuState()

/**
 * Decides whether a sideways-opening menu fits outside the sidebar. The menu is
 * anchored to the bar, not to its 30px button, so the bar's inner edge is what
 * decides: left-docked menus grow rightward from it, right-docked ones grow
 * leftward, and each checks the viewport edge it is heading toward.
 */
function sideMenuOverflows(wrap: HTMLElement, width: number): boolean {
  return sideMenuWouldOverflow(
    wrap,
    width,
    placementState.mode.value === 'right',
    window.innerWidth
  )
}

function emitAction(type: 'new-tab' | 'split-h' | 'split-v' | 'broadcast' | 'ssh-connect') {
  emit('action', type)
  newMenuOpen.value = false
}

function onDocTouchStart(e: TouchEvent) {
  if (pluginWrapRef.value && !pluginWrapRef.value.contains(e.target as Node)) {
    pluginMenuOpen.value = false
  }
  if (newMenuWrapRef.value && !newMenuWrapRef.value.contains(e.target as Node)) {
    newMenuOpen.value = false
  }
}

function openPlugin(pluginId: string, title?: string) {
  emit('open-plugin', pluginId, title)
  pluginMenuOpen.value = false
}

function openMarket() {
  openPlugin(PLUGIN_MARKET_ID, t('settings.plugins.market'))
}

function onDocMenuMouseDown(e: MouseEvent) {
  if (pluginWrapRef.value && !pluginWrapRef.value.contains(e.target as Node)) {
    pluginMenuOpen.value = false
  }
  if (newMenuWrapRef.value && !newMenuWrapRef.value.contains(e.target as Node)) {
    newMenuOpen.value = false
  }
}

watch([pluginMenuOpen, newMenuOpen], ([pluginOpen, newOpen]) => {
  if (pluginOpen || newOpen) {
    document.addEventListener('touchstart', onDocTouchStart, { passive: true })
    document.addEventListener('mousedown', onDocMenuMouseDown)
  } else {
    document.removeEventListener('touchstart', onDocTouchStart)
    document.removeEventListener('mousedown', onDocMenuMouseDown)
  }
  if (newOpen) {
    nextTick(() => {
      const wrap = newMenuWrapRef.value
      if (!wrap) return
      const rect = wrap.getBoundingClientRect()
      newMenuAlignRight.value = rect.right + NEW_MENU_WIDTH > window.innerWidth
      newMenuOverflowFlip.value = isVertical.value && sideMenuOverflows(wrap, NEW_MENU_WIDTH)
    })
  }
  if (pluginOpen) {
    nextTick(() => {
      const wrap = pluginWrapRef.value
      if (!wrap) return
      pluginMenuOverflowFlip.value = isVertical.value && sideMenuOverflows(wrap, PLUGIN_MENU_WIDTH)
    })
  }
})

// ── Sidebar width drag (vertical placements only) ────────────
const {
  resizing,
  start: startSidebarResize,
  reset: resetSidebarWidth,
  stop: stopSidebarResize,
} = useSidebarResize({
  isVertical,
  getMode: () => placementState.mode.value,
  setWidth: (width) => placementState.setSidebarWidth(width),
  onSettled: updateFades,
})

function onResizeMouseDown(e: MouseEvent) {
  startSidebarResize(e)
}

function onResizeTouchStart(e: TouchEvent) {
  startSidebarResize(e)
}

const drag = usePaneDrag()
const feedback = useDetachedWindowFeedback()

const {
  dragOverId,
  scrollTabIntoView,
  onTabMouseDown,
  onTabTouchStart,
  onTabClick,
  onTabTouchEnd,
  cleanup: cleanupDrag,
} = useTabDrag({
  drag,
  activePaneId: computed(() => props.activePaneId),
  findTabElement,
  onActivate: (paneId: string) => emit('activate', paneId),
  onReorder: (fromId: string, toId: string) => emit('reorder', fromId, toId),
  onMergeTabIntoPane: (tabId: string, paneId: string, zone) =>
    emit('merge-tab-into-pane', tabId, paneId, zone),
  // Dropping a tab outside the main window tears it off into its own window,
  // matching the native tab-strip gesture. Same eligibility as the menu item:
  // desktop app only, and never on the mobile layout (which has no native
  // window to open and must not show detach hints).
  canDetachTab: (tabId: string) => {
    const tab = props.tabs.find((candidate) => candidate.paneId === tabId)
    return tab?.type === 'terminal' && isTauri() && !props.isMobile
  },
  onDetach: (tabId: string) => emit('detach-to-window', tabId),
})

defineExpose({ hasTab, scrollTabIntoView })

onBeforeUnmount(() => {
  cleanupDrag()
  stopSidebarResize()
  tabsListRef.value?.removeEventListener('scroll', updateFades)
  tabsListRef.value?.removeEventListener('wheel', onTabsWheel)
  window.removeEventListener('resize', updateFades)
  document.removeEventListener('mousedown', onDocMouseDown)
  document.removeEventListener('mousedown', onDocMenuMouseDown)
  document.removeEventListener('touchstart', onDocTouchStart)
})
</script>

<style scoped src="./TabBar.css"></style>
