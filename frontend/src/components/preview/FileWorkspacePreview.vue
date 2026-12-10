<template>
  <div
    v-if="visible"
    ref="rootEl"
    tabindex="-1"
    class="file-workspace"
    :class="inLeaf ? ['in-leaf'] : [layout.direction.value]"
  >
    <div
      v-if="!inLeaf"
      class="file-workspace-divider"
      @mousedown.prevent="startDrag"
      @touchstart.prevent="startDrag"
    ></div>
    <div class="file-workspace-panel">
      <div class="file-workspace-toolbar">
        <button
          type="button"
          :disabled="!nav.canGoBack.value"
          :title="t('filePreview.back')"
          :aria-label="t('filePreview.back')"
          @click="doGoBack"
        >
          <ArrowLeft :size="12" />
        </button>
        <button
          type="button"
          :disabled="!nav.canGoForward.value"
          :title="t('filePreview.forward')"
          :aria-label="t('filePreview.forward')"
          @click="doGoForward"
        >
          <ArrowRight :size="12" />
        </button>
        <button
          type="button"
          :title="t('filePreview.refresh')"
          :aria-label="t('filePreview.refresh')"
          @click="onHeaderRefresh"
        >
          <RotateCw :size="12" />
        </button>
        <div class="file-workspace-cwd-wrap">
          <span
            class="file-workspace-cwd"
            :title="cwdLabel"
            @click="recentDropdownOpen = !recentDropdownOpen"
            >{{ cwdShort }}</span
          >
          <div
            v-if="recentDropdownOpen"
            class="file-workspace-cwd-backdrop"
            @click="recentDropdownOpen = false"
          ></div>
          <FileRecentDropdown
            :visible="recentDropdownOpen"
            @select="onRecentSelect"
            @close="recentDropdownOpen = false"
          />
        </div>
        <button
          v-if="!inLeaf"
          type="button"
          :title="t('filePreview.close')"
          :aria-label="t('filePreview.close')"
          @click="close"
        >
          <X :size="12" />
        </button>
      </div>
      <input :ref="setUploadInput" type="file" multiple class="sr-only" @change="ops.onFilePick" />
      <div
        ref="fileWorkspaceBodyRef"
        class="file-workspace-body"
        @dragover.prevent
        @dragenter.prevent="onWorkspaceDragEnter($event)"
        @dragleave="ops.onWorkspaceDragLeave()"
        @drop.prevent="onWorkspaceDrop($event)"
      >
        <div v-if="ops.dragging.value" class="file-workspace-drop-overlay">
          {{ t('filePreview.dropHint') }}
        </div>
        <div
          v-if="layout.narrow.value && layout.drawerOpen.value"
          class="file-workspace-drawer-backdrop"
          @click="layout.closeDrawer"
        ></div>
        <button
          v-if="layout.narrow.value && !layout.drawerOpen.value"
          type="button"
          class="file-workspace-drawer-fab"
          :title="t('app.fileWorkspace')"
          :aria-label="t('app.fileWorkspace')"
          @click="layout.openDrawer"
        >
          <Menu :size="14" />
          <span>{{ t('app.fileWorkspace') }}</span>
        </button>
        <div
          v-if="treeVisible"
          ref="treeWrapRef"
          class="file-workspace-tree-wrap"
          :class="{
            narrow: layout.narrow.value,
            'drawer-open': layout.narrow.value && layout.drawerOpen.value,
          }"
          :style="layout.treeWrapStyle.value"
        >
          <FileWorkspaceLeftHeader
            :mode="leftHeaderMode"
            :change-count="changeCount"
            :refresh-busy="leftHeaderMode === 'changes' ? changesLoading : refreshBusy"
            :narrow="layout.narrow.value"
            @switch-files="switchToFiles"
            @switch-changes="switchToChanges"
            @open-search="openSearch(true)"
            @new-file="startNewFile"
            @new-folder="startNewFolder"
            @refresh="onHeaderRefresh"
            @collapse-all="collapseAll"
            @close-search="closeSearch"
            @close-drawer="layout.closeDrawer"
          />
          <div
            v-if="previewErr && !searchOpen && leftViewMode === 'tree'"
            class="file-workspace-error"
            role="alert"
          >
            <span class="file-workspace-error-text">{{ previewErrText }}</span>
            <button type="button" class="file-workspace-error-retry" @click="retryPreviewErr">
              {{ t('filePreview.retry') }}
            </button>
          </div>
          <div
            v-show="!searchOpen && leftViewMode === 'tree'"
            ref="treeHostRef"
            class="file-workspace-tree tree-host"
            tabindex="0"
            role="tree"
            :aria-label="t('filePreview.treeAriaLabel')"
            @click.stop
            @pointerdown.capture="bumpTreePointerTs"
            @pointerdown="treeKeyboard.onTreePointerDown"
            @keydown="treeKeyboard.onTreeKeydown"
            @focus="treeKeyboard.onTreeFocus"
            @contextmenu.prevent="ctxMenu.onTreeBgContextMenu"
          >
            <TreeRows
              :pane-id="paneId"
              :depth="0"
              rel-path=""
              :workspace-root="cwdLabel"
              :cache="childCache"
              :expanded="expanded"
              :selected-rel="selectedRel ?? undefined"
              :ctx-target-rel="ctxMenu.contextMenu.value?.rel || undefined"
              :inline-create="inlineCreateForTree"
              :inline-placeholder="inlineInputPlaceholder"
              :inline-rename="inlineRename ?? undefined"
              :git-status="gitStatusMap"
              @toggle="onToggle"
              @select-file="trySelectFile"
              @open-file-pinned="tryOpenFilePinned"
              @select-dir="trySelectDir"
              @inline-create-commit="onInlineCreateCommit"
              @inline-create-cancel="onInlineCreateCancel"
              @inline-rename-commit="onInlineRenameCommit"
              @inline-rename-cancel="onInlineRenameCancel"
              @context-menu="ctxMenu.onTreeContextMenu"
              @long-press="ctxMenu.onTreeLongPress"
              @move-entry="ctxMenu.onMoveEntry"
              @swipe-action="onSwipeAction"
              @upload-to-dir="onUploadToDir"
            />
          </div>
          <FileSearchPanel
            v-if="searchOpen"
            ref="searchPanelRef"
            :pane-id="apiPaneId"
            :is-ssh="isSsh"
            @open-file="onSearchOpenFile"
            @close="closeSearch"
          />
          <ChangesPanel
            v-if="leftViewMode === 'changes'"
            :state="changesState"
            :data="changesData"
            :groups="changeGroups"
            :selected-path="selectedChangePath"
            :error="changesError"
            :root-hint="rootHint"
            :staged-count="stagedCount"
            @open="openChange"
            @retry="refresh"
            @back="switchToFiles"
            @move="moveSelection"
            @open-selected="openSelected"
          />
        </div>
        <div
          v-if="treeVisible && !layout.narrow.value"
          class="file-workspace-tree-splitter"
          :title="t('filePreview.treeWidthHint')"
          @mousedown.prevent="(e) => layout.startTreeWidthDrag(e, fileWorkspaceBodyRef)"
          @touchstart.prevent="(e) => layout.startTreeWidthDragTouch(e, fileWorkspaceBodyRef)"
          @dblclick.prevent="layout.resetTreeWidthToAuto"
        ></div>
        <div class="file-workspace-preview-wrap">
          <button
            v-if="!layout.narrow.value"
            type="button"
            class="tree-collapse-btn"
            :title="collapseToggleTitle"
            @click="toggleTreeVisibility"
          >
            <component :is="collapseIcon" :size="12" />
          </button>
          <EditorSplitContainer
            :layout="editorSplit.editorLayout.value"
            :active-leaf-id="editorSplit.activeEditorLeafId.value"
            :pane-id="apiPaneId"
            :show-header="editorSplit.isSplit.value"
            :reveal="searchReveal"
            @focus="(id: string) => editorSplit.focusEditorPane(id)"
            @activate-tab="onActivateTab"
            @close-tab="onCloseTab"
            @close-tabs="onCloseTabs"
            @set-tab-preview="onSetTabPreview"
            @split="onSplitGroup"
            @close-group="onCloseGroup"
            @copy-tab-path="onCopyTabPath"
            @reorder-tab="
              (leafId, tabId, targetId, after) =>
                editorSplit.reorderTabInLeaf(leafId, tabId, targetId, after)
            "
            @move-tab="
              (sourceLeafId, tabId, targetLeafId) =>
                editorSplit.moveTabToPane(sourceLeafId, tabId, targetLeafId)
            "
            @split-tab="
              (sourceLeafId, tabId, targetLeafId, position) =>
                editorSplit.splitTabToEdge(sourceLeafId, tabId, targetLeafId, position)
            "
            @file-drop="onEditorFileDrop"
          />
        </div>
      </div>
    </div>
  </div>
  <FileWorkspaceOverlays
    :visible="visible"
    :narrow="layout.narrow.value"
    :pane-id="apiPaneId"
    :menu="ctxMenu"
    :is-bookmarked="ctxIsBookmarked"
    :delete-message="deleteConfirmMessage"
    :delete-kbd-label="deleteKbdLabel"
    :fetch-dirs="fetchList"
    :toggle-bookmark="ctxToggleBookmark"
    :open-to-side="ctxOpenToSide"
  />
</template>

<script setup lang="ts">
import { ref, computed, watch, onMounted, onBeforeUnmount, nextTick, toRef } from 'vue'
import { useI18n } from '../../composables/settings/useI18n'
import { getApiBase } from '../../composables/shared/apiBase'
import { copyToClipboard } from '../../utils/clipboard'
import { usePaneResize } from '../../composables/layout/usePaneResize'
import { useFileNavigation, useSelectedPath } from '../../composables/workspace/useFileNavigation'
import { useFileWorkspaceLayout } from '../../composables/workspace/useFileWorkspaceLayout'
import { useFileWorkspaceWatch } from '../../composables/workspace/useFileWorkspaceWatch'
import { useFileWorkspaceContextActions } from '../../composables/workspace/useFileWorkspaceContextActions'
import { useFileWorkspaceNavigation } from '../../composables/workspace/useFileWorkspaceNavigation'
import { useFileWorkspaceUpload } from '../../composables/workspace/useFileWorkspaceUpload'
import { useFileWorkspaceShell } from '../../composables/workspace/useFileWorkspaceShell'
import { useFileWorkspaceDisplay } from '../../composables/workspace/useFileWorkspaceDisplay'
import { useEditorSplit } from '../../composables/workspace/useEditorSplit'
import { setActiveLeaf } from '../../composables/workspace/useEditorRegistry'
import { useFileWorkspaceActiveEditor } from '../../composables/workspace/useFileWorkspaceActiveEditor'
import { provideTabBufferStore } from '../../composables/layout/useTabBufferStore'
import { saveFileWorkspaceState } from '../../composables/workspace/useFileWorkspaceState'
import { setEditorSplitForCursorGroup } from '../../composables/workspace/useCursorGroup'
import { useFileOperations } from '../../composables/workspace/useFileOperations'
import { singleElRef } from '../../utils/singleElRef'
import { useTreeContextMenu } from '../../composables/workspace/useTreeContextMenu'
import {
  useTreeKeyboard,
  deleteShortcutLabel,
  isMacPlatform,
} from '../../composables/keyboard/useTreeKeyboard'
import { useInlineCreateRename } from '../../composables/workspace/useInlineCreateRename'
import {
  useFileWorkspaceBoot,
  withWorkspaceErrorRel,
  workspaceErrorKind,
  type WorkspaceError,
} from '../../composables/workspace/useFileWorkspaceBoot'
import { useFileWorkspaceTree } from '../../composables/workspace/useFileWorkspaceTree'
import { useFileWorkspaceTabs } from '../../composables/workspace/useFileWorkspaceTabs'
import { useFileWorkspaceSearch } from '../../composables/workspace/useFileWorkspaceSearch'
import {
  registerWorkspaceNavigator,
  unregisterWorkspaceNavigator,
} from '../../lsp/workspaceNavigator'
import { useChangesView } from '../../composables/workspace/useChangesView'
import { bumpDiffEpoch } from '../../composables/workspace/useDiffView'
import { takePendingFileReveal } from '../../composables/workspace/pendingFileReveal'
import { TreeRows } from '../workspace/TreeRows'
import type { DirEntry } from '../workspace/TreeRows'
import EditorSplitContainer from '../workspace/EditorSplitContainer.vue'
import FileWorkspaceOverlays from '../workspace/FileWorkspaceOverlays.vue'
import FileSearchPanel from '../workspace/FileSearchPanel.vue'
import ChangesPanel from '../workspace/ChangesPanel.vue'
import FileWorkspaceLeftHeader from '../workspace/FileWorkspaceLeftHeader.vue'
import { useRecentFiles } from '../../composables/workspace/useRecentAccess'
import { useWorkspaceBookmarks } from '../../composables/workspace/useWorkspaceBookmarks'
import FileRecentDropdown from '../workspace/FileRecentDropdown.vue'
import {
  ArrowLeft,
  ArrowRight,
  Menu,
  PanelLeftClose,
  PanelLeftOpen,
  RotateCw,
  X,
} from 'lucide-vue-next'

const props = withDefaults(
  defineProps<{
    visible: boolean
    paneId: string
    inLeaf?: boolean
    shellType?: string
    initialPath?: string
    sourcePaneId?: string
    /** Rendered inside a floating window: suppress the global side effects
     *  (workspace/leaf registration, window listeners) that a split leaf owns. */
    isWindow?: boolean
  }>(),
  { inLeaf: true, isWindow: false }
)
const treeCollapsed = defineModel<boolean>('treeCollapsed', { default: false })
const emit = defineEmits<{
  close: []
  navigate: [path: string]
  'update:canGoBack': [v: boolean]
  'update:canGoForward': [v: boolean]
}>()

const { t } = useI18n()

// Terminal paneId that owns this leaf; needed for workspace API calls
// (list/cwd/git-status) which look up the PTY session. Falls back to the
// leaf's own paneId for legacy leaves without sourcePaneId.
const apiPaneId = computed(() => props.sourcePaneId || props.paneId)

/** Remote panes browse the SSH host; local-only affordances must hide. */
const isSsh = computed(() => props.shellType === 'ssh')

// --- Shared state ---
const cwdLabel = ref('')
const childCache = ref<Record<string, DirEntry[]>>({})
const expanded = ref<Set<string>>(new Set())
const lastTreePointerTs = ref(0)
const gitStatusMap = ref<Record<string, string>>({})
const recentDropdownOpen = ref(false)
const fileWorkspaceBodyRef = ref<HTMLElement | null>(null)
const rootEl = ref<HTMLElement | null>(null)
const treeWrapRef = ref<HTMLElement | null>(null)
const treeHostRef = ref<HTMLElement | null>(null)

const selectedRel = ref<string | null>(null)
const selectedIsDir = ref(false)
const previewErr = ref<WorkspaceError | null>(null)

// --- Composables ---
const nav = useFileNavigation()
const layout = useFileWorkspaceLayout()
const recentFiles = useRecentFiles()
const workspaceBookmarks = useWorkspaceBookmarks()
const tabBuffers = provideTabBufferStore()
const editorSplit = useEditorSplit({
  paneId: () => apiPaneId.value,
  isTabDirty: (tab) => tabBuffers.isDirty(tab),
  onTabRemoved: (tab) => tabBuffers.drop(tab.id),
  onTabReset: (tab) => tabBuffers.reset(tab.id),
})
const { selectedPath: globalSelectedPath } = useSelectedPath()

const { activeHandle, activeDirty, activeEditorText, activeEditorBaseline, meta } =
  useFileWorkspaceActiveEditor(editorSplit)

// Keep selectedRel in sync with active editor pane. When focus moves to a
// different pane (or the displayed file is deleted), the tree highlight
// follows the active leaf and selectedIsDir resets - clicking a directory
// only sets selectedIsDir temporarily until focus shifts.
watch(
  () => editorSplit.activeLeaf.value?.filePath,
  (fp) => {
    selectedRel.value = fp ?? null
    selectedIsDir.value = false
  }
)
watch(
  () => editorSplit.activeEditorLeafId.value,
  () => {
    // A floating window must not hijack the global active editor leaf.
    if (props.isWindow) return
    setActiveLeaf(editorSplit.activeEditorLeafId.value ?? null)
  },
  { immediate: true }
)

// Forward declarations keep the extraction order readable: these closures are
// only invoked after setup has finished constructing every composable.
async function fetchList(rel: string): Promise<DirEntry[]> {
  return tree.fetchList(rel)
}

const tabs = useFileWorkspaceTabs({
  split: editorSplit,
  buffers: tabBuffers,
  nav,
  selectedRel,
  selectedIsDir,
  globalSelectedPath,
  absolutePath: (rel) => ops.absolutePath(rel),
  emitNavigate: (absPath) => emit('navigate', absPath),
  recordRecent: (absPath, name) => recentFiles.recordFile(absPath, name),
  closeDrawer: layout.closeDrawer,
  isNarrow: () => layout.narrow.value,
  t,
  // Watcher bursts already debounce here; the changes list coalesces again on
  // its own schedule, and open diff viewers re-read the epoch.
  onGitChange: () => {
    void tree.fetchGitStatus()
    changes.scheduleRefresh()
    bumpDiffEpoch()
  },
})

const {
  inlineCreate,
  inlineRename,
  startNewFile,
  startNewFolder,
  onInlineCreateCommit,
  onInlineCreateCancel,
  onInlineRenameCommit,
  onInlineRenameCancel,
} = useInlineCreateRename({
  paneId: apiPaneId,
  cwdLabel,
  selectedRel,
  selectedIsDir,
  childCache,
  expanded,
  parentRelPath: (rel) => ops.parentRelPath(rel),
  ensureChildren: (rel) => tree.ensureChildren(rel),
  onSelectFile: tabs.selectFile,
  onSelectDir: tabs.selectDir,
  onPathRenamed: tabs.rewriteOpenTabs,
  t,
})

const ops = useFileOperations({
  paneId: () => apiPaneId.value,
  selectedRel,
  selectedIsDir,
  meta,
  childCache,
  expanded,
  inlineCreate,
  cwdLabel,
  ensureChildren: (rel) => tree.ensureChildren(rel),
  emit: (event, path) => emit(event, path),
  t,
})

/**
 * `ref="ops.fileInputRef"` looks reasonable but Vue resolves string refs
 * against setup-state keys only, so a dotted name lands in `$refs` and the
 * composable's ref stays null — which made the picker open nothing. A function
 * ref writes straight into the ref the composable reads.
 */
const setUploadInput = singleElRef(ops.fileInputRef)

const ctxMenu = useTreeContextMenu({
  selectedRel,
  selectedIsDir,
  meta,
  editorDirty: activeDirty,
  editorText: activeEditorText,
  editorBaseline: activeEditorBaseline,
  childCache,
  expanded,
  inlineCreate,
  inlineRename,
  narrow: layout.narrow,
  isSsh,
  absolutePath: ops.absolutePath,
  parentRelPath: (rel) => ops.parentRelPath(rel),
  ensureChildren: (rel) => tree.ensureChildren(rel),
  deleteSelected: ops.deleteSelected,
  onSelectFile: tabs.selectFile,
  onSelectDir: tabs.selectDir,
  triggerUpload: ops.triggerUpload,
  downloadFile: ops.downloadFile,
  paneId: () => apiPaneId.value,
  isPathDirty: tabs.isPathDirty,
  onDeleted: tabs.closeTabsForPath,
  onPathMoved: tabs.rewriteOpenTabs,
  t,
  // Escape from a keyboard-opened menu returns focus to its row.
  onMenuClosed: (rel: string) => treeKeyboard.focusRow(rel),
})

/** Shortcut hints in the context menu follow the platform the UI runs on. */
const deleteKbdLabel = deleteShortcutLabel(isMacPlatform())

const treeKeyboard = useTreeKeyboard({
  container: treeHostRef,
  expanded,
  selectedRel,
  onToggle: (rel) => tree.onToggle(rel),
  onOpen: (rel) => void tabs.trySelectFile(rel),
  onRename: (rel, isDir) => {
    inlineRename.value = {
      rel,
      isDir,
      value: rel.split('/').pop() || rel,
      error: '',
    }
  },
  onDelete: (rel, isDir) => ctxMenu.requestDelete(rel, isDir),
  onMenu: (rel, isDir, x, y) => ctxMenu.openMenuAt(rel, isDir, x, y),
})

const tree = useFileWorkspaceTree({
  paneId: () => apiPaneId.value,
  isSsh: () => isSsh.value,
  cwdLabel,
  childCache,
  expanded,
  gitStatusMap,
  previewErr,
  selectedRel,
  treeWrapRef,
  reloadAll: () => reloadAll(),
})

// Template-facing names for the extracted modules.
const { refreshBusy, refreshTree, collapseAll, onToggle } = tree
const {
  trySelectFile,
  trySelectDir,
  onActivateTab,
  onCloseTab,
  onCloseTabs,
  onSetTabPreview,
  onSplitGroup,
  onCloseGroup,
  onCopyTabPath,
  onEditorFileDrop,
} = tabs

const {
  searchOpen,
  searchPanelRef,
  searchReveal,
  revealFileAt,
  openSearch,
  closeSearch,
  onSearchOpenFile,
  onWorkspaceSearchKeydown,
} = useFileWorkspaceSearch({
  visible: () => props.visible,
  treeCollapsed,
  layout,
  treeWrapRef,
  bodyRef: fileWorkspaceBodyRef,
  ensureParentsExpanded: tree.ensureParentsExpanded,
  selectFile: tabs.selectFile,
  scrollSelectedIntoView: tree.scrollSelectedIntoView,
})

const changes = useChangesView({
  paneId: () => apiPaneId.value,
  editorSplit,
  cwdLabel,
  t,
  openFromChanges: tabs.openFromChanges,
  searchOpen,
  closeSearch,
  gitStatusMap,
  reloadTree: refreshTree,
})
// Search (including ⇧⌘F) is a Files sub-view; the composable keeps the modes
// exclusive. These names are what the template binds to.
// prettier-ignore
const {
  leftView: leftViewMode, headerMode: leftHeaderMode, changeCount, groups: changeGroups,
  selectedPath: selectedChangePath, rootHint, stagedCount, refresh, openChange,
  moveSelection, openSelected, switchToFiles, switchToChanges, onHeaderRefresh,
  restore: restoreLeftView, state: changesState, data: changesData, error: changesError,
  loading: changesLoading,
} = changes

watch(nav.canGoBack, (v) => emit('update:canGoBack', v), { immediate: true })
watch(nav.canGoForward, (v) => emit('update:canGoForward', v), { immediate: true })

// --- File Watch ---
const { connectTreeWatchSocket, disconnectTreeWatchSocket } = useFileWorkspaceWatch({
  apiPaneId,
  isSsh,
  cwdLabel,
  expanded,
  childCache,
  fetchList,
  fetchGitStatus: tree.fetchGitStatus,
  onWatchedFileChanged: tabs.onWatchedFileChanged,
  onWatchedFileDeleted: tabs.onWatchedFileDeleted,
})

const {
  reloadAll,
  captureState,
  boot,
  openFromTerminal: openFromTerminalFromBoot,
} = useFileWorkspaceBoot({
  paneId: toRef(props, 'paneId'),
  sourcePaneId: toRef(props, 'sourcePaneId'),
  visible: toRef(props, 'visible'),
  shellType: toRef(props, 'shellType'),
  initialPath: toRef(props, 'initialPath'),
  childCache,
  expanded,
  cwdLabel,
  previewErr,
  meta,
  selectedRel,
  selectedIsDir,
  inlineCreate,
  contextMenu: ctxMenu.contextMenu,
  editorLayout: editorSplit.editorLayout,
  activeEditorLeafId: editorSplit.activeEditorLeafId,
  activeLeaf: editorSplit.activeLeaf,
  ensureChildren: (rel) => tree.ensureChildren(rel),
  onSelectFile: tabs.selectFile,
  onSelectDir: tabs.selectDir,
  connectTreeWatchSocket,
  disconnectTreeWatchSocket,
  fetchGitStatus: tree.fetchGitStatus,
})

/**
 * User-initiated open (terminal path click / recent list). Boot restores,
 * rename reselects and delete reselects call `selectFile` directly, so they
 * never arrive here and never prompt.
 */
// --- Computed ---
const {
  previewErrText,
  cwdShort,
  inlineCreateForTree,
  inlineInputPlaceholder,
  treeVisible,
  collapseIcon,
  collapseToggleTitle,
  toggleTreeVisibility,
  ctxIsBookmarked,
  deleteConfirmMessage,
} = useFileWorkspaceDisplay({
  t,
  previewErr,
  cwdLabel,
  inlineCreate,
  treeCollapsed,
  layout,
  contextMenu: ctxMenu.contextMenu,
  deleteConfirm: ctxMenu.deleteConfirm,
  selectedRel,
  isBookmarked: (path) => workspaceBookmarks.isBookmarked(path),
  absolutePath: (rel) => ops.absolutePath(rel),
})

const { ctxToggleBookmark, ctxOpenToSide } = useFileWorkspaceContextActions({
  contextMenu: ctxMenu.contextMenu,
  selectedRel,
  closeContextMenu: ctxMenu.closeContextMenu,
  toggleBookmark: (name, path, isDir) => workspaceBookmarks.toggleBookmark(name, path, isDir),
  absolutePath: (rel) => ops.absolutePath(rel),
  openInNewPane: (rel, isDir) => tabs.openInNewPane(rel, isDir),
})
// --- Navigation ---
const { doGoBack, doGoForward } = useFileWorkspaceNavigation({
  canGoBack: () => nav.canGoBack.value,
  canGoForward: () => nav.canGoForward.value,
  goBack: () => nav.goBack(),
  goForward: () => nav.goForward(),
  ensureParentsExpanded: (rel) => tree.ensureParentsExpanded(rel),
  scrollSelectedIntoView: () => tree.scrollSelectedIntoView(),
  selectDir: (rel) => tabs.selectDir(rel),
  selectFile: (rel) => tabs.selectFile(rel),
})

// --- Tree interactions ---

const { onUploadToDir } = useFileWorkspaceUpload({
  traverseEntry: (entry, base) => ops.traverseEntry(entry as never, base),
  uploadFiles: (files, dir) => ops.uploadFiles(files, dir),
})

const { startDrag } = usePaneResize('.file-workspace', layout.direction)

const {
  openFromTerminal,
  retryPreviewErr,
  onSwipeAction,
  close,
  onRecentSelect,
  onWorkspaceDragEnter,
  onWorkspaceDrop,
  bumpTreePointerTs,
  tryOpenFilePinned,
  getCurrentPath,
  focus,
} = useFileWorkspaceShell({
  paneId: toRef(props, 'paneId'),
  visible: toRef(props, 'visible'),
  inLeaf: toRef(props, 'inLeaf'),
  isWindow: toRef(props, 'isWindow'),
  apiPaneId,
  cwdLabel,
  selectedRel,
  rootEl,
  bodyRef: fileWorkspaceBodyRef,
  layout,
  ops,
  editorSplit,
  setEditorSplitForCursorGroup,
  setActiveLeaf,
  leftViewMode,
  captureState,
  saveFileWorkspaceState,
  boot,
  restoreLeftView,
  takePendingFileReveal,
  openFromTerminalFromBoot,
  scrollSelectedIntoView: () => tree.scrollSelectedIntoView(),
  previewErr,
  reloadAll,
  childCache,
  ensureChildren: (rel) => tree.ensureChildren(rel),
  revealFileAt,
  onSearchOpenFile,
  selectFilePinned: (rel) => void tabs.selectFile(rel, { pin: true }),
  recentDropdownOpen,
  emitClose: () => emit('close'),
  hasContextMenu: () => ctxMenu.contextMenu.value != null,
  closeContextMenu: ctxMenu.closeContextMenu,
  getApiBase,
  disconnectTreeWatch: disconnectTreeWatchSocket,
  onWorkspaceSearchKeydown,
  lastTreePointerTs,
  markWorkspaceDragEnter: () => ops.onWorkspaceDragEnter(),
  markWorkspaceDrop: (event) => ops.onWorkspaceDrop(event),
})

defineExpose({
  focus,
  openFromTerminal,
  getCurrentPath,
  reloadAll,
  deleteSelected: ops.deleteSelected,
  startNewFile,
  startNewFolder,
  openDrawer: layout.openDrawer,
  toggleDrawer: layout.toggleDrawer,
  drawerOpen: layout.drawerOpen,
  canGoBack: nav.canGoBack,
  canGoForward: nav.canGoForward,
  goBack: doGoBack,
  goForward: doGoForward,
})
</script>

<style scoped src="../../styles/file-workspace-preview.css"></style>

<style scoped>
/* The root is focusable only so pane activation can move DOM focus here. */
.file-workspace:focus {
  outline: none;
}
</style>

<style src="../../styles/file-workspace-preview-global.css"></style>
