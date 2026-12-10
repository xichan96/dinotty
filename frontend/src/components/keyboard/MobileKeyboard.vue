<template>
  <div v-show="visible" id="mobile-kb" ref="barRef">
    <!-- Default mode: suggestion bar on top -->
    <div v-show="kbMode === 'default'" class="mkb-kb-bar">
      <SuggestionBar
        :suggestions="suggestions"
        @select="onSuggestionSelect"
        @edit="onSuggestionEdit"
        @expand="onExpandHistory"
      />
      <button
        type="button"
        class="mkb-collapse-btn"
        @mousedown.prevent="requestHide()"
        @touchstart.prevent="requestHide()"
      >
        ▼
      </button>
    </div>

    <!-- Action mode: text input on top -->
    <div v-show="kbMode === 'action'" class="mkb-kb-bar">
      <div class="mkb-text-input-glow" :class="{ 'mkb-glow-active': !textInputFocused }">
        <textarea
          ref="textInputRef"
          v-model="textInput"
          class="mkb-text-input"
          :class="{ 'mkb-text-input-focused': textInputFocused }"
          :placeholder="t('mobileKb.actionPlaceholder')"
          enterkeyhint="send"
          rows="1"
          @focus="onTextInputFocus"
          @blur="onTextInputBlur"
          @input="resizeTextInput"
          @compositionstart="onCompositionStart"
          @compositionend="onCompositionEnd"
          @keydown.enter.exact.prevent="sendTextInput"
        />
      </div>
      <button
        v-show="!textInputFocused"
        type="button"
        class="mkb-collapse-btn"
        @mousedown.prevent="requestHide()"
        @touchstart.prevent="requestHide()"
      >
        ▼
      </button>
    </div>

    <!-- Toolbar (visible when textarea focused) -->
    <div v-show="textInputFocused" class="mkb-toolbar">
      <button
        type="button"
        class="mkb-tool-btn"
        :title="t('mobileKb.insertMacFile')"
        @mousedown.prevent="showFilePicker = true"
      >
        <FolderOpen :size="18" />
      </button>
      <input
        v-if="!isTauri()"
        ref="phoneFileInputRef"
        type="file"
        accept="*/*"
        multiple
        hidden
        @change="onPhoneFileInputChange"
      />
      <button
        v-if="!isTauri()"
        type="button"
        class="mkb-tool-btn"
        :title="t('mobileKb.insertPhoneFile')"
        :disabled="phoneUploading"
        @mousedown.prevent="openPhoneFilePicker"
      >
        <LoaderCircle v-if="phoneUploading" :size="18" class="mkb-spin" />
        <Upload v-else :size="18" />
      </button>
      <button
        v-if="pasteSupported"
        type="button"
        class="mkb-tool-btn"
        :title="t('mobileKb.phonePaste')"
        @mousedown.prevent="onPhonePaste"
      >
        <ClipboardPaste :size="18" />
      </button>
      <button
        v-if="globalSelectedPath"
        type="button"
        class="mkb-tool-btn mkb-path-chip"
        @mousedown.prevent="onFilePickerSelect(globalSelectedPath!)"
      >
        <FileText :size="14" />
        <span class="mkb-path-label">{{ globalSelectedPath!.split('/').pop() }}</span>
      </button>
      <button
        type="button"
        class="mkb-tool-btn"
        :title="t('mobileKb.newline')"
        @mousedown.prevent="insertTextAtCaret('\n')"
      >
        <CornerDownLeft :size="18" />
        <span class="mkb-btn-label">{{ t('mobileKb.newline') }}</span>
      </button>
      <button
        type="button"
        class="mkb-tool-btn mkb-btn-danger"
        :title="t('mobileKb.deleteLine')"
        @mousedown.prevent="deleteSelectedOrLogicalLine"
      >
        <Trash2 :size="18" />
        <span class="mkb-btn-label">{{ t('mobileKb.deleteLine') }}</span>
      </button>
      <button
        type="button"
        class="mkb-tool-btn mkb-dismiss-btn"
        :title="t('mobileKb.dismissKeyboard')"
        :aria-label="t('mobileKb.dismissKeyboard')"
        @mousedown.prevent.stop="dismissSystemKeyboard"
        @click.prevent.stop="dismissSystemKeyboard"
      >
        <KeyboardOff :size="18" />
      </button>
    </div>

    <div
      v-if="toolbarQuickKeyDefs.length"
      v-show="textInputFocused"
      class="mkb-toolbar mkb-toolbar-quick-row"
    >
      <div class="mkb-toolbar-quick-strip">
        <MkbKey
          v-for="(key, i) in toolbarQuickKeyDefs"
          :key="`${key.l}-${key.s ?? key.sp ?? i}-${i}`"
          class="mkb-toolbar-quick-key"
          :k="key"
          :state="modState"
          @key-press="onKeyPress"
          @app-action="onToolbarAppAction"
          @special="onSpecial"
        />
      </div>
    </div>

    <div v-if="phoneUploading" class="mkb-upload-progress">
      <div class="mkb-upload-progress-track">
        <div class="mkb-upload-progress-fill" :style="{ width: `${phoneUploadProgress}%` }"></div>
      </div>
      <span>{{ phoneUploadProgressLabel() }}</span>
    </div>

    <!-- Swipeable panels container -->
    <div v-show="!textInputFocused" ref="swipeContainerRef" class="mkb-swipe-container">
      <div class="mkb-swipe-track" :style="swipeTrackStyle">
        <!-- Main keyboard panel -->
        <div id="mkb-main-panel">
          <!-- Row 1: ` 1-0 - = ⌫ -->
          <MkbRow
            :keys="row1"
            :state="modState"
            @key-press="onKeyPress"
            @app-action="onAppAction"
            @special="onSpecial"
          />
          <!-- Row 2: tab q-p [ ] \ -->
          <MkbRow
            :keys="row2"
            :state="modState"
            @key-press="onKeyPress"
            @app-action="onAppAction"
            @special="onSpecial"
          />
          <!-- Row 3: ⌨ a-l ; ' ↵ (stagger) -->
          <MkbRow
            :keys="row3"
            :state="modState"
            stagger="asdf"
            @key-press="onKeyPress"
            @app-action="onAppAction"
            @special="onSpecial"
          />
          <!-- Rows 4-5 with arrow cluster -->
          <div class="mkb-rows-45">
            <div class="mkb-rows-45-main">
              <MkbRow
                :keys="row4zxcv"
                :state="modState"
                @key-press="onKeyPress"
                @app-action="onAppAction"
                @special="onSpecial"
              />
              <MkbRow
                :keys="row5bottom"
                :state="modState"
                @key-press="onKeyPress"
                @app-action="onAppAction"
                @special="onSpecial"
              />
            </div>
            <div class="mkb-arrow-cluster">
              <MkbKey
                :k="arrowUp"
                :state="modState"
                @key-press="onKeyPress"
                @app-action="onAppAction"
                @special="onSpecial"
              />
              <div class="mkb-arrow-cluster-bot">
                <MkbKey
                  :k="arrowLeft"
                  :state="modState"
                  @key-press="onKeyPress"
                  @app-action="onAppAction"
                  @special="onSpecial"
                />
                <MkbKey
                  :k="arrowDown"
                  :state="modState"
                  @key-press="onKeyPress"
                  @app-action="onAppAction"
                  @special="onSpecial"
                />
                <MkbKey
                  :k="arrowRight"
                  :state="modState"
                  @key-press="onKeyPress"
                  @app-action="onAppAction"
                  @special="onSpecial"
                />
              </div>
            </div>
          </div>
        </div>

        <!-- Action panel -->
        <div id="mkb-action-panel">
          <MkbRow
            :keys="actionFirstRow"
            :state="modState"
            @key-press="onKeyPress"
            @app-action="onAppAction"
            @special="onSpecial"
          />
          <MkbRow
            v-for="(r, i) in actionFollowingRows"
            :key="i"
            :keys="r"
            :state="modState"
            @key-press="onKeyPress"
            @app-action="onAppAction"
            @special="onSpecial"
          />
          <div
            class="mkb-action-bottom"
            :style="{ '--ak-enter-width': (actionBottom.enter_width ?? 0.28) * 100 + '%' }"
          >
            <div class="mkb-action-grid">
              <div v-for="(row, ri) in actionBottomRows" :key="ri" class="mkb-action-grid-row">
                <MkbKey
                  v-for="(key, ki) in row"
                  :key="ki"
                  :k="key"
                  :state="modState"
                  @key-press="onKeyPress"
                  @app-action="onAppAction"
                  @special="onSpecial"
                />
              </div>
            </div>
            <MkbKey
              :k="actionEnter"
              :state="modState"
              @key-press="onKeyPress"
              @app-action="onAppAction"
              @special="onSpecial"
            />
          </div>
        </div>
      </div>
      <!-- /mkb-swipe-track -->
    </div>
    <!-- /mkb-swipe-container -->

    <!-- Swipe indicator dots (outside overflow-hidden container) -->
    <div
      v-show="!textInputFocused"
      class="mkb-swipe-dots"
      @touchstart.passive="onSwipeStart"
      @touchmove.passive="onSwipeMove"
      @touchend="onSwipeEnd"
    >
      <span
        class="mkb-dot"
        :class="{ active: kbMode === 'default' }"
        @click="switchMode('default')"
      ></span>
      <span
        class="mkb-dot"
        :class="{ active: kbMode === 'action' }"
        @click="switchMode('action')"
      ></span>
    </div>

    <HistoryPanel
      v-if="showHistoryPanel"
      :items="allSuggestions"
      @select="onHistoryPanelSelect"
      @delete="onHistoryPanelDelete"
      @close="showHistoryPanel = false"
    />

    <FilePickerModal
      :visible="showFilePicker"
      :pane-id="paneId"
      @update:visible="showFilePicker = $event"
      @select="onFilePickerSelect"
    />
  </div>
</template>

<script lang="ts">
export const SPLIT_DELAY_MS = 50
</script>

<script setup lang="ts">
import { ref, reactive, computed, watch, onMounted, onBeforeUnmount, nextTick } from 'vue'
import MkbRow from './MkbRow.vue'
import MkbKey from './MkbKey.vue'
import SuggestionBar from './SuggestionBar.vue'
import HistoryPanel from './HistoryPanel.vue'
import FilePickerModal from '@/components/preview/FilePickerModal.vue'
import type { AppActionOptions, ModState } from './mkbTypes'
import { useSettings, onThemeChange, onTextChange } from '@/composables/settings/useSettings'
import { useI18n } from '@/composables/settings/useI18n'
import { useHistory } from '@/composables/keyboard/useHistory'
import {
  FolderOpen,
  FileText,
  Upload,
  LoaderCircle,
  CornerDownLeft,
  ClipboardPaste,
  Trash2,
  KeyboardOff,
} from 'lucide-vue-next'
import { useSelectedPath } from '@/composables/workspace/useFileNavigation'
import { useMobileKeyboardUpload } from '@/composables/keyboard/useMobileKeyboardUpload'
import { isTauri } from '@/composables/app/useTransport'
import { formatMB, useUpload, type UploadProgress } from '@/composables/workspace/useUpload'
import type { UploadResponse } from '@/types/uploads'
import { useToast } from 'vue-toastification'
import { useTextareaMetrics } from '@/composables/ui/useTextareaMetrics'
import { useSwipePanel } from '@/composables/layout/useSwipePanel'
import { useMobileKeyboardViewport } from './useMobileKeyboardViewport'
import { useMobileKeyboardCommands } from './useMobileKeyboardCommands'
import { useKeyboardLayout } from '@/composables/keyboard/useKeyboardLayout'
import type { KeyboardContext, KeyboardHostEventMap } from '../../../../plugin-api/index'
import { hasCollapseGuard } from '@/utils/keyboardGuardMode'
import {
  applyMobileTerminalModifiers,
  emptyMobileTerminalModifiers,
  mobileTerminalModifierActive,
  type MobileTerminalModifiers,
} from '@/utils/terminalInputCore'
import {
  parseKeyboardSpecial,
  type KeyboardModifierFamily,
  type KeyboardSpecialId,
} from '@/utils/keyboardSpecialKeys'
import { resolveResponsiveToastPosition } from '@/utils/toastPosition'

const props = defineProps<{
  ctx: KeyboardContext
}>()

// Legacy prop surface (visible/paneId/getSendFn) collapsed into the single ctx
// prop; these computeds keep the template and watchers unchanged.
const visible = computed(() => props.ctx.visible.value)
const paneId = computed(() => props.ctx.activePaneId.value ?? '')

function requestHide() {
  props.ctx.visible.value = false
}

const { settings } = useSettings()
const { t } = useI18n()
const toast = useToast()
const { suggestions, fetchSuggestions, fetchDebounced } = useHistory()
const { selectedPath: globalSelectedPath } = useSelectedPath()
const { uploadFiles, uploadErrorStatus } = useUpload()

const showHistoryPanel = ref(false)
const allSuggestions = ref<import('@/composables/keyboard/useHistory').SuggestionItem[]>([])
const showFilePicker = ref(false)
const barRef = ref<HTMLElement>()
const swipeContainerRef = ref<HTMLElement>()
const textInputRef = ref<HTMLTextAreaElement>()
const textInput = ref('')
const textInputFocused = ref(false)
const kbMode = ref<'default' | 'action'>('action')
const inputBuffer = ref('')
let blurTimer: ReturnType<typeof setTimeout> | null = null
let composing = false
let sendLocked = false
let sendGeneration = 0
let componentMounted = false

watch(paneId, () => {
  if (!sendLocked) return
  sendLocked = false
  sendGeneration++
})

const { applyHeight, updateHeight, armIfSystemKeyboardOpen } = useMobileKeyboardViewport({
  visible,
  kbMode,
  barRef,
  swipeContainerRef,
  textInputRef,
  textInputFocused,
  guardMode: () => settings.keyboard_guard_mode,
  resizeTextInput: () => resizeTextInput(),
  resetTextareaMetrics: () => resetTextareaMetrics(),
  dismissSystemKeyboard,
  onViewportResize: (cb) => props.ctx.onViewportResize(cb),
})

const {
  resetTextareaMetrics,
  getTextareaMetrics,
  restoreTextInputPadding,
  resetTextInputHeight,
  resizeTextInput,
} = useTextareaMetrics({
  textInputRef,
  barRef,
  updateHeight,
})

const unsubThemeMetrics = onThemeChange(resetTextareaMetrics)
const unsubTextMetrics = onTextChange(resetTextareaMetrics)

const {
  swipeStartX,
  swipeStartY,
  swipeDeltaX,
  swiping,
  swipeTransition,
  swipeTrackStyle,
  onSwipeStart,
  onSwipeMove,
  onSwipeEnd,
  switchMode,
} = useSwipePanel({
  kbMode,
  barRef,
  applyHeight,
  fetchSuggestions,
})

const modifierModes = reactive<MobileTerminalModifiers>(emptyMobileTerminalModifiers())
const activeModifierSpecial = reactive<Partial<Record<KeyboardModifierFamily, KeyboardSpecialId>>>(
  {}
)
const modState = computed<ModState>(() => ({
  ctrl: mobileTerminalModifierActive(modifierModes.ctrl),
  shift: mobileTerminalModifierActive(modifierModes.shift),
  alt: mobileTerminalModifierActive(modifierModes.alt),
  meta: mobileTerminalModifierActive(modifierModes.meta),
  locked: {
    ctrl: modifierModes.ctrl === 'locked',
    shift: modifierModes.shift === 'locked',
    alt: modifierModes.alt === 'locked',
    meta: modifierModes.meta === 'locked',
  },
  activeSpecial: activeModifierSpecial,
}))

const {
  row1,
  row2,
  row3,
  row4zxcv,
  arrowUp,
  arrowDown,
  arrowLeft,
  arrowRight,
  row5bottom,
  kbswitchAction,
  actionFirstRow,
  actionFollowingRows,
  actionBottom,
  actionBottomRows,
  actionEnter,
  pasteSupported,
  toolbarQuickKeyDefs,
  withActionFooterClass,
  mapActionFooterRow,
} = useKeyboardLayout({ kbMode, settings })

function onTextInputFocus() {
  if (blurTimer) {
    clearTimeout(blurTimer)
    blurTimer = null
  }
  textInputFocused.value = true
  // Arm iOS-dismiss detection now if the system keyboard is ALREADY open — e.g.
  // the user moved focus here from the search or preview-address input without
  // the keyboard closing, so no fresh open edge will arm it. Without this, a
  // later iOS dismiss would not fall back to the shortcut keyboard.
  armIfSystemKeyboardOpen()
  props.ctx.events.emit('typing-change', { focused: true })
  nextTick(resizeTextInput)
}

function onTextInputBlur() {
  if (blurTimer) clearTimeout(blurTimer)
  blurTimer = setTimeout(() => {
    if (document.activeElement === textInputRef.value) {
      blurTimer = null
      return
    }
    textInputFocused.value = false
    props.ctx.events.emit('typing-change', { focused: false })
    resetTextInputHeight()
    nextTick(updateHeight)
    blurTimer = null
  }, 100)
}

function dismissSystemKeyboard() {
  // Lift the sticky-typing guard BEFORE blurring so the terminal becomes
  // focusable again the moment the user leaves typing mode.
  props.ctx.events.emit('typing-change', { focused: false })
  // Hide the toolbar immediately so a quick follow-up tap on the same area
  // does not fall through to a quick-key button while the 100ms blur debounce
  // is still holding `textInputFocused` true.
  textInputFocused.value = false
  textInputRef.value?.blur()
  props.ctx.events.emit('dismiss', undefined)
}

function onCompositionStart() {
  composing = true
}

function onCompositionEnd() {
  composing = false
}

function clearSentText() {
  textInput.value = ''
  textInputRef.value?.focus()
  nextTick(resizeTextInput)
}

async function sendTextInput() {
  if (composing || sendLocked) return
  const text = textInput.value
  if (text.includes('\0') || text.includes('\x1b')) return
  if (!props.ctx.activePaneId.value) return
  if (!text) {
    void props.ctx.send('active', '\r')
    return
  }

  const direct = settings.quick_send_threshold > 0 && text.length <= settings.quick_send_threshold
  if (!direct) {
    void props.ctx.send('active', text)
    clearSentText()
    return
  }

  sendLocked = true
  const generation = ++sendGeneration
  try {
    const textLeg = props.ctx.send('active', text)
    clearSentText()
    await textLeg
    await new Promise<void>((resolve) => setTimeout(resolve, SPLIT_DELAY_MS))
    if (componentMounted && generation === sendGeneration) void props.ctx.send('active', '\r')
  } catch {
    // Rejected text leg: degrade to two-stage (no \r). Transport already logged.
  } finally {
    if (generation === sendGeneration) sendLocked = false
  }
}

function onKeyPress(ch: string) {
  if (sendLocked) return
  const before = { ...modifierModes }
  const applied = applyMobileTerminalModifiers(ch, before)
  Object.assign(modifierModes, applied.modifiers)
  const cc = ch.length === 1 ? ch.charCodeAt(0) : -1
  if (ch === '\r' || ch === '\n' || ch === '\x1b[A' || ch === '\x1b[B') {
    inputBuffer.value = ''
  } else if (cc === 127 || cc === 8) {
    inputBuffer.value = inputBuffer.value.slice(0, -1)
  } else if (
    mobileTerminalModifierActive(before.ctrl) ||
    mobileTerminalModifierActive(before.meta)
  ) {
    inputBuffer.value = ''
  } else if (ch.length === 1 && cc >= 32) {
    inputBuffer.value += applied.data.startsWith('\x1b') ? applied.data.slice(1) : applied.data
  } else {
    inputBuffer.value = ''
  }

  void props.ctx.send('active', applied.data)
  if (kbMode.value === 'default') fetchDebounced(inputBuffer.value || undefined)
}

function onAppAction(id: string, options: AppActionOptions) {
  if (sendLocked) return
  props.ctx.events.emit('app-action', { id, options })
}

function onToolbarAppAction(id: string, options: AppActionOptions) {
  if (id === 'insertWorkspaceFile') {
    showFilePicker.value = true
    return
  }
  if (id === 'uploadMobileFile') {
    openPhoneFilePicker()
    return
  }
  if (id === 'pasteTerminal') {
    void onPhonePaste()
    return
  }
  if (id === 'term.newline') {
    insertTextAtCaret('\n')
    return
  }
  if (id === 'term.deleteToLineStart') {
    deleteSelectedOrLogicalLine()
    return
  }
  onAppAction(id, options)
}

function onSpecial(sp: string) {
  const parsed = parseKeyboardSpecial(sp)
  if (parsed?.entry.modifier) {
    const family = parsed.entry.modifier
    modifierModes[family] =
      modifierModes[family] === 'off' ? (parsed.behavior === 'lock' ? 'locked' : 'once') : 'off'
    if (modifierModes[family] !== 'off') activeModifierSpecial[family] = parsed.id
  }
  if (sp === 'kbswitch') {
    switchMode(kbMode.value === 'action' ? 'default' : 'action')
  }
  if (sp === 'bookmarks') {
    props.ctx.events.emit('bookmarks', undefined)
  }
}

const {
  onSuggestionSelect,
  onSuggestionEdit,
  onExpandHistory,
  onHistoryPanelSelect,
  onHistoryPanelDelete,
  replaceTextInputRange,
  insertTextAtCaret,
  onFilePickerSelect,
  deleteSelectedOrLogicalLine,
} = useMobileKeyboardCommands({
  send: (target, data) => props.ctx.send(target, data),
  hasActivePane: () => !!props.ctx.activePaneId.value,
  kbMode,
  inputBuffer,
  textInput,
  textInputRef,
  resizeTextInput: () => resizeTextInput(),
  showHistoryPanel,
  showFilePicker,
  allSuggestions,
  fetchSuggestions,
})

const {
  phoneFileInputRef,
  phoneUploading,
  phoneUploadProgress,
  phoneUploadProgressLabel,
  openPhoneFilePicker,
  onPhoneFileInputChange,
  onPhonePaste,
} = useMobileKeyboardUpload({
  t,
  toast,
  uploadFiles,
  uploadErrorStatus,
  insertTextAtCaret,
  emitUploadStatus: (data) => props.ctx.events.emit('upload-status', data),
  pasteSupported,
})

watch(visible, (v) => {
  if (!v) Object.assign(modifierModes, emptyMobileTerminalModifiers())
})

watch(globalSelectedPath, () => {
  if (
    globalSelectedPath.value &&
    visible.value &&
    !hasCollapseGuard(settings.keyboard_guard_mode)
  ) {
    props.ctx.visible.value = false
  }
})

function onWheelCollapse() {
  if (visible.value) props.ctx.visible.value = false
}

onMounted(() => {
  componentMounted = true
  fetchSuggestions()
  resetTextInputHeight()
})

onBeforeUnmount(() => {
  componentMounted = false
  Object.assign(modifierModes, emptyMobileTerminalModifiers())
  // Release typing mode explicitly. The pending blur timer would otherwise fire
  // after this component is gone, when its emit no longer reaches the parent —
  // leaving the parent's typing flag stuck true and, with it, the sticky guard
  // that disables every terminal's helper textarea. That happens for real when
  // the session drops mid-typing and the authenticated subtree unmounts: after
  // re-login every newly attached pane would come up unfocusable.
  if (blurTimer) {
    clearTimeout(blurTimer)
    blurTimer = null
  }
  textInputFocused.value = false
  props.ctx.events.emit('typing-change', { focused: false })
  if (sendLocked) {
    sendLocked = false
    sendGeneration++
  }
  unsubThemeMetrics()
  unsubTextMetrics()
  props.ctx.setDesiredHeight(0)
})
</script>

<style scoped src="./MobileKeyboard.css"></style>
