<template>
  <div
    ref="containerRef"
    class="terminal-pane-container"
    @contextmenu.prevent="onContextMenu"
    @touchstart="onTouchStart"
    @touchmove="onTouchMove"
    @touchend="onTouchEnd"
    @touchcancel="onTouchCancel"
  >
    <div ref="wrapperRef" class="terminal-pane"></div>
    <button
      v-if="scrollPos && !scrollPos.state.isAltScreen && !scrollPos.state.atBottom"
      class="back-to-bottom-pill"
      type="button"
      aria-label="Scroll to bottom"
      tabindex="-1"
      @click.stop="scrollToBottom"
      @mousedown.prevent
      @touchstart.stop
    >
      <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
        <path
          d="M4 6l4 4 4-4"
          fill="none"
          stroke="currentColor"
          stroke-width="1.6"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      </svg>
    </button>
    <div
      v-if="showScrollbar"
      ref="scrollbarTrackRef"
      class="terminal-scrollbar"
      :class="{ 'is-active': scrollbarVisible }"
      :style="{ '--terminal-scrollbar-width': scrollbarWidthPx }"
    >
      <div
        ref="scrollbarThumbRef"
        class="terminal-scrollbar-thumb"
        :style="{ height: `${thumbHeightPct}%`, top: `${thumbTopPct}%` }"
        @touchstart.stop.prevent="onScrollbarTouchStart"
        @touchmove.stop.prevent="onScrollbarTouchMove"
        @touchend.stop="onScrollbarTouchEnd"
        @touchcancel.stop="onScrollbarTouchEnd"
      ></div>
    </div>
    <div v-if="uploadInProgress" class="terminal-upload-progress">
      <div class="terminal-upload-progress-track">
        <div class="terminal-upload-progress-fill" :style="{ width: `${uploadProgress}%` }"></div>
      </div>
      <span>{{ uploadProgressLabel() }}</span>
    </div>
    <SearchBar
      v-if="searchVisible && terminal"
      :terminal="terminal"
      @close="searchVisible = false"
    />
  </div>
  <TerminalContextMenu
    :visible="menuVisible"
    :x="menuX"
    :y="menuY"
    :selected-text="menuSelectedText"
    :link-type="linkType"
    :link-target="linkTarget"
    :pane-id="props.paneId"
    :is-ssh="!!props.sshHost"
    @close="closeMenu"
    @copy="onMenuCopy"
    @paste="onMenuPaste"
    @find="toggleSearch"
    @select-all="onMenuSelectAll"
    @open-file="onMenuOpenFile"
    @open-link="onMenuOpenLink"
    @open-in-browser="onMenuOpenInBrowser"
    @reveal-file="onMenuRevealFile"
    @split-horizontal="emit('splitHorizontal')"
    @split-vertical="emit('splitVertical')"
    @toggle-broadcast="emit('toggleBroadcast')"
    @new-local-terminal="emit('newLocalTerminal')"
  />
  <SelectionHandles
    :visible="handlesVisible"
    :start-x="handleStartX"
    :start-y="handleStartY"
    :end-x="handleEndX"
    :end-y="handleEndY"
    @drag="onHandleDrag"
    @drag-end="onHandleDragEnd"
  />
</template>

<script setup lang="ts">
import { ref, shallowRef, onMounted, onBeforeUnmount, nextTick } from 'vue'
import type { Terminal } from '@xterm/xterm'
import { TerminalInstance } from '../../composables/terminal/useTerminal'
import type { MobileTerminalModifiers } from '../../utils/terminalInput'
import { copyToClipboard } from '../../utils/clipboard'
import { useTerminalContextMenu } from '../../composables/terminal/useTerminalContextMenu'
import { useTerminalTouchSelection } from '../../composables/terminal/useTerminalTouchSelection'
import { useTerminalPaneControls } from '../../composables/terminal/useTerminalPaneControls'
import { readText as readClipboardText } from '@tauri-apps/plugin-clipboard-manager'
import { isTauri, tauriInvoke } from '../../composables/app/useTransport'
import { apiUrl, authFetch, getApiBase } from '../../composables/shared/apiBase'
import SearchBar from './SearchBar.vue'
import TerminalContextMenu from './TerminalContextMenu.vue'
import SelectionHandles from './SelectionHandles.vue'
import { shellEscapePath } from '../../utils/shell'
import { resolveResponsiveToastPosition } from '../../utils/toastPosition'
import { useToast } from 'vue-toastification'
import { useI18n } from '../../composables/settings/useI18n'
import { useUpload } from '../../composables/workspace/useUpload'
import { useScrollPosition, type ScrollPositionHandle } from '../../composables/ui/useScrollPosition'
import { useIsMobile } from '../../composables/ui/useIsMobile'
import { useSettings } from '../../composables/settings/useSettings'
import { useUploadProgress } from '../../composables/workspace/useUploadProgress'
import { useScrollbarState } from '../../composables/ui/useScrollbarState'
import { openUrlInSystemBrowser } from '../../utils/openExternalUrl'

const props = defineProps<{
  paneId: string
  sshHost?: string // "user@host:port" for SSH tabs
  /** Detached windows must use WebSocket even when Tauri IPC is available:
   *  `TauriIpcTransport` is single-owner per pane and would kick the main
   *  window off a pane both windows render. See `createTransport`. */
  forceWebSocket?: boolean
}>()

const emit = defineEmits<{
  titleChange: [title: string]
  shellInfo: [shell: string]
  connect: []
  disconnect: []
  fileClick: [path: string, line?: number, column?: number]
  previewLink: [url: string]
  linkActivate: []
  input: [data: string]
  reconnect: []
  splitHorizontal: []
  splitVertical: []
  toggleBroadcast: []
  newLocalTerminal: []
}>()

const wrapperRef = ref<HTMLElement>()
const containerRef = ref<HTMLElement>()
const scrollbarTrackRef = ref<HTMLElement>()
const scrollbarThumbRef = ref<HTMLElement>()
const scrollPos = shallowRef<ScrollPositionHandle | null>(null)
const { isMobile } = useIsMobile()
const { settings } = useSettings()

// F2 - mobile-web custom scrollbar (scrollback only). Reuses the step-0 observer.
const {
  scrollbarVisible,
  scrollbarWidthPx,
  showScrollbar,
  thumbHeightPct,
  thumbTopPct,
  bumpScrollbarActivity,
  scrollbarLineFromClientY,
  onScrollbarDragTo,
  onScrollbarTouchStart,
  onScrollbarTouchMove,
  onScrollbarTouchEnd,
  dispose: disposeScrollbar,
} = useScrollbarState({
  scrollPos,
  scrollbarTrackRef,
  scrollbarThumbRef,
  isMobile,
  settings,
  onScrollToLine: (line: number) => {
    terminal?.xterm?.scrollToLine(line)
  },
})

let terminal: TerminalInstance | null = null
let paneAlive = true
let insertQueue = Promise.resolve()
const searchVisible = ref(false)
const toast = useToast()
const { t } = useI18n()
const { uploadFilesOneByOne, uploadErrorStatus } = useUpload()
const {
  uploadInProgress,
  uploadProgress,
  uploadLoaded,
  uploadTotal,
  uploadProcessing,
  beginUploadProgress,
  uploadProgressLabel,
  updateUploadProgress,
  finishUploadProgress,
  uploadErrorMessage,
} = useUploadProgress({ t, uploadErrorStatus })

// Context menu state

// Long-press state (mobile)
const getTerminal = () => terminal

const {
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
} = useTerminalContextMenu({
  paneId: props.paneId,
  getTerminal: () => terminal,
  pasteFromClipboard: (text, autoEnter, focusTerminal) =>
    pasteFromClipboard(text, autoEnter, focusTerminal),
  emitFileClick: (path, line, column) => emit('fileClick', path, line, column),
  emitPreviewLink: (url) => emit('previewLink', url),
  toast,
  t,
})

const {
  pendingFocus,
  focus,
  blur,
  fit,
  isComposing,
  sendData,
  setVirtualModifiers,
  pasteFromClipboard,
  setOutputListener,
  toggleSearch,
  scrollToBottom,
  adjustFontSize,
  resetFontSize,
} = useTerminalPaneControls({
  getTerminal: () => terminal,
  paneAlive: { value: paneAlive } as any,
  searchVisible,
  scrollPos,
})

const {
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
} = useTerminalTouchSelection({
  getTerminal: () => terminal,
  container: () => containerRef.value ?? null,
  menuVisible,
  menuX,
  menuY,
  menuSelectedText,
})

onMounted(() => {
  terminal = new TerminalInstance(props.paneId, { forceWebSocket: props.forceWebSocket })
  paneAlive = true
  const self = terminal
  if (props.sshHost) self.sshHost = props.sshHost
  self.onTitleChange = (tv) => emit('titleChange', tv)
  self.onShellInfo = (s) => emit('shellInfo', s)
  self.onConnect = () => emit('connect')
  self.onDisconnect = () => emit('disconnect')
  self.onInput = (data) => emit('input', data)
  self.onReconnect = () => emit('reconnect')
  self.onFileClick = (target, x, y) => {
    emit('linkActivate')
    setFileLinkTarget(target.path, target.line, target.column)
    if (x != null && y != null) {
      menuX.value = x
      menuY.value = y
    }
  }
  self.onPreviewLink = (url, x, y) => {
    emit('linkActivate')
    setPreviewLinkTarget(url, x, y)
  }
  // Primary link activation opens directly instead of showing the menu (#306).
  self.onPreviewLinkOpen = (url) => {
    emit('linkActivate')
    try {
      const parsed = new URL(url)
      if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return
      emit('previewLink', url)
    } catch {
      // Ignore malformed terminal links.
    }
  }
  self.onPreviewLinkHover = (url) => {
    hoveredLinkUrl.value = url
  }
  self.onFileLinkHover = (path) => {
    hoveredFilePath.value = path
  }
  self.onFileUpload = async (files) => {
    // Attach the settle handlers synchronously so a fast-rejecting upload can never
    // surface as an unhandled rejection while an earlier insert is still queued.
    beginUploadProgress()
    const uploadResult = uploadFilesOneByOne(files, {
      synthesizeNames: true,
      onProgress: updateUploadProgress,
    })
      .then(
        (data) => ({ data }),
        (err) => ({ err })
      )
      .finally(finishUploadProgress)
    const doInsert = async () => {
      try {
        const result = await uploadResult
        if ('err' in result) throw result.err
        const data = result.data
        if (!paneAlive) return
        const saved = data.saved ?? []
        if (saved.length) self.sendData(saved.map(shellEscapePath).join(' ') + ' ', true)
        window.dispatchEvent(new CustomEvent('dinotty-upload-status', { detail: data }))
        if (data.errors?.length) {
          toast.error(data.errors.join('\n'), { position: resolveResponsiveToastPosition() })
        } else {
          toast.success(t('mobileKb.uploadDone'), { position: resolveResponsiveToastPosition() })
        }
      } catch (err) {
        if (!paneAlive) return
        toast.error(uploadErrorMessage(err), { position: resolveResponsiveToastPosition() })
      }
    }
    const insertTurn = insertQueue.then(() => doInsert()).catch(() => undefined)
    insertQueue = insertTurn
    await insertTurn
  }

  requestAnimationFrame(() => {
    if (wrapperRef.value) {
      terminal!.attach(wrapperRef.value)
      if (terminal!.xterm) scrollPos.value = useScrollPosition(terminal!.xterm)
      if (pendingFocus.value) {
        pendingFocus.value = false
        terminal!.focus()
      }
    }
  })
})

onBeforeUnmount(() => {
  paneAlive = false
  stopAutoScroll()
  scrollPos.value?.dispose()
  scrollPos.value = null
  disposeScrollbar()
  terminal?.destroy()
  terminal = null
})

defineExpose({
  getTerminal,
  focus,
  blur,
  fit,
  sendData,
  setVirtualModifiers,
  pasteFromClipboard,
  setOutputListener,
  toggleSearch,
  adjustFontSize,
  resetFontSize,
  isComposing,
})
</script>

<style scoped src="./TerminalPane.css"></style>
