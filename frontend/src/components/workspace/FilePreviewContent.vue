<template>
  <div ref="rootEl" class="file-workspace-preview">
    <div v-if="previewLoading" class="file-workspace-placeholder">
      {{ t('filePreview.loading') }}
    </div>
    <div v-else-if="previewErr" class="file-workspace-placeholder err">{{ previewErr }}</div>
    <div v-else-if="!selectedRel || selectedIsDir" class="file-workspace-placeholder">
      {{ t('filePreview.pickFile') }}
    </div>
    <template v-else>
      <ImagePreview
        v-if="meta?.kind === 'image'"
        :src="rawUrl"
        :alt="csvFilePath"
        :file-key="csvFilePath"
      />
      <video
        v-else-if="meta?.kind === 'video'"
        class="file-media"
        controls
        playsinline
        preload="metadata"
        :src="rawUrl"
      ></video>
      <div v-else-if="meta?.kind === 'audio'" class="file-audio-player">
        <audio
          ref="audioRef"
          class="file-audio-el"
          preload="metadata"
          :src="rawUrl"
          @timeupdate="$emit('audioTimeUpdate', $event)"
          @loadedmetadata="$emit('audioLoadedMetadata', $event)"
          @ended="$emit('audioEnded', $event)"
        />
        <div class="file-audio-head">
          <div class="file-audio-cover">♪</div>
          <div class="file-audio-meta">
            <div class="file-audio-title" :title="audioTitle">{{ audioTitle }}</div>
            <div class="file-audio-sub" :title="audioSub">{{ audioSub }}</div>
          </div>
        </div>
        <div class="file-audio-bar">
          <span class="file-audio-time">{{ audioTimeNow }}</span>
          <input
            class="file-audio-seek"
            type="range"
            min="0"
            max="1000"
            step="1"
            :value="audioSeekValue"
            @input="$emit('audioSeekInput', $event)"
          />
          <span class="file-audio-time">{{ audioTimeTotal }}</span>
        </div>
        <div class="file-audio-controls">
          <button type="button" class="file-audio-btn" @click="$emit('seekAudio', -15)">⟲15</button>
          <button type="button" class="file-audio-btn play" @click="$emit('toggleAudio')">
            {{ audioPlaying ? '❚❚' : '▶' }}
          </button>
          <button type="button" class="file-audio-btn" @click="$emit('seekAudio', 15)">15⟳</button>
          <div class="file-audio-spacer"></div>
          <span class="file-audio-vol-ico">🔊</span>
          <input
            class="file-audio-vol"
            type="range"
            min="0"
            max="100"
            step="1"
            :value="audioVolValue"
            @input="$emit('audioVolumeInput', $event)"
          />
        </div>
      </div>
      <iframe v-else-if="meta?.kind === 'pdf'" class="file-pdf" :src="rawUrl"></iframe>
      <CsvPreview
        v-else-if="
          isCsvFile && csvShowTable && (meta?.kind === 'text' || meta?.kind === 'unsupported')
        "
        :content="meta?.content ?? editorText"
        :file-path="csvFilePath"
        :raw-url="rawUrl"
        :source-available="meta?.kind === 'text'"
        :truncated="!!meta?.truncated"
        @show-source="showCsvSource"
      />
      <template v-else-if="meta?.kind === 'html'">
        <div class="file-editor-root">
          <div class="file-editor-chrome">
            <span v-if="editorDirty" class="file-editor-dirty">{{
              t('filePreview.modified')
            }}</span>
            <button
              type="button"
              class="file-editor-tab"
              @click="$emit('update:htmlShowPreview', false)"
            >
              {{ t('filePreview.source') }}
            </button>
            <button
              type="button"
              class="file-editor-tab"
              @click="$emit('update:htmlShowPreview', true)"
            >
              {{ t('filePreview.preview') }}
            </button>
            <span class="file-editor-spacer"></span>
            <button
              v-if="showSave"
              type="button"
              class="file-editor-save"
              :disabled="!canSaveEditor"
              @click="$emit('saveEditor')"
            >
              {{ t('filePreview.save') }}
            </button>
          </div>
          <iframe
            v-if="htmlShowPreview"
            class="file-pdf"
            :title="t('filePreview.preview')"
            :sandbox="htmlSandbox"
            :srcdoc="htmlPreviewSrcdoc"
          ></iframe>
          <MonacoEditor
            v-else
            :model-value="editorText"
            :language="language"
            :readonly="readOnly || !!meta?.truncated"
            :file-path="filePath"
            :file-uri="enableLsp && !meta?.truncated ? meta?.uri : undefined"
            :prefer-model-content="!editorDirty"
            :pane-id="paneId"
            :leaf-id="leafId"
            @update:model-value="$emit('update:editorText', $event)"
            @save="$emit('saveEditor')"
            @selection-change="(p) => $emit('selection-change', p)"
          />
        </div>
      </template>
      <LogPreview
        v-else-if="isLogFile && meta?.kind === 'text'"
        :meta="meta"
        :raw-url="rawUrl"
        :file-path="filePath"
        :pane-id="paneId"
        :leaf-id="leafId"
        :editor-text="editorText"
        :editor-dirty="editorDirty"
        :show-save="showSave"
        :can-save-editor="canSaveEditor"
        :read-only="readOnly"
        @update:editor-text="$emit('update:editorText', $event)"
        @save-editor="$emit('saveEditor')"
        @selection-change="(p) => $emit('selection-change', p)"
      />
      <IpynbPreview
        v-else-if="isIpynb && meta?.kind === 'text'"
        :content="meta?.content ?? editorText"
        :file-path="ipynbFilePath"
        :raw-url="rawUrl"
        :truncated="!!meta?.truncated"
        :pane-id="paneId"
        :leaf-id="leafId"
        :show-save="showSave"
        :editor-text="editorText"
        :editor-dirty="editorDirty"
        :can-save-editor="canSaveEditor"
        :read-only="readOnly"
        @update:editor-text="$emit('update:editorText', $event)"
        @save-editor="$emit('saveEditor')"
        @selection-change="(payload) => $emit('selection-change', payload)"
      />
      <StructuredPreview
        v-else-if="structuredFormat !== null && meta?.kind === 'text'"
        :content="meta?.content ?? editorText"
        :file-path="structuredFilePath"
        :format="structuredFormat"
        :raw-url="rawUrl"
        :truncated="!!meta?.truncated"
        :editor-text="editorText"
        :editor-dirty="editorDirty"
        :show-save="showSave"
        :can-save-editor="canSaveEditor"
        :pane-id="paneId"
        :leaf-id="leafId"
        :outline-open="outlineOpen"
        :outline-available="outlineAvailable"
        :outline-panel-id="outlinePanelId"
        :read-only="readOnly"
        @update:editor-text="$emit('update:editorText', $event)"
        @save-editor="$emit('saveEditor')"
        @selection-change="(payload) => $emit('selection-change', payload)"
        @toggle-outline="$emit('toggle-outline')"
      />
      <SvgPreview
        v-else-if="isSvgFile && meta?.kind === 'text'"
        :content="meta?.content ?? editorText"
        :editor-text="editorText"
        :file-path="csvFilePath"
        :raw-url="rawUrl"
        :truncated="!!meta?.truncated"
        :editor-dirty="editorDirty"
        :show-save="showSave"
        :can-save-editor="canSaveEditor"
        :pane-id="paneId"
        :leaf-id="leafId"
        :read-only="readOnly"
        @update:editor-text="$emit('update:editorText', $event)"
        @save-editor="$emit('saveEditor')"
        @selection-change="(payload) => $emit('selection-change', payload)"
      />
      <template v-else-if="meta?.kind === 'text' || meta?.kind === 'markdown'">
        <div class="file-editor-root">
          <div class="file-editor-chrome">
            <span v-if="editorDirty" class="file-editor-dirty">{{
              t('filePreview.modified')
            }}</span>
            <template v-if="isCsvFile">
              <button
                type="button"
                class="file-editor-tab"
                data-testid="csv-table-button"
                @click="showCsvTable"
              >
                {{ t('csvPreview.table') }}
              </button>
              <button type="button" class="file-editor-tab active">
                {{ t('filePreview.source') }}
              </button>
            </template>
            <template v-else-if="meta?.kind === 'markdown'">
              <button
                type="button"
                class="file-editor-tab"
                @click="$emit('update:mdShowPreview', false)"
              >
                {{ t('filePreview.source') }}
              </button>
              <button
                type="button"
                class="file-editor-tab"
                @click="$emit('update:mdShowPreview', true)"
              >
                {{ t('filePreview.preview') }}
              </button>
            </template>
            <span class="file-editor-spacer"></span>
            <button
              v-if="outlineAvailable"
              type="button"
              class="file-editor-outline"
              :class="{ active: outlineOpen }"
              :aria-pressed="outlineOpen ? 'true' : 'false'"
              :aria-controls="outlinePanelId"
              :title="t('outline.toggle')"
              :aria-label="t('outline.toggle')"
              @click="$emit('toggle-outline')"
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
            <button
              v-if="showSave"
              type="button"
              class="file-editor-save"
              :disabled="!canSaveEditor"
              @click="$emit('saveEditor')"
            >
              {{ t('filePreview.save') }}
            </button>
          </div>
          <div
            v-if="meta?.kind === 'markdown' && mdShowPreview"
            ref="mdPreviewEl"
            class="file-md file-md-body file-editor-preview"
            @click="onMarkdownPreviewClick"
            v-html="markdownEditorHtml"
          ></div>
          <MonacoEditor
            v-else
            :model-value="editorText"
            :language="language"
            :readonly="readOnly || !!meta?.truncated"
            :file-path="filePath"
            :file-uri="enableLsp && !meta?.truncated ? meta?.uri : undefined"
            :prefer-model-content="!editorDirty"
            :pane-id="paneId"
            :leaf-id="leafId"
            @update:model-value="$emit('update:editorText', $event)"
            @save="$emit('saveEditor')"
            @selection-change="(p) => $emit('selection-change', p)"
          />
        </div>
      </template>
      <SpreadsheetPreview
        v-else-if="meta?.kind === 'spreadsheet'"
        :raw-url="rawUrl"
        :file-path="csvFilePath"
        :pane-id="paneId"
      />
      <div v-else-if="meta?.kind === 'office'" class="file-office">
        <div v-if="officeLoading" class="file-workspace-placeholder">
          {{ t('filePreview.loading') }}
        </div>
        <div v-else-if="officeErr" class="file-workspace-placeholder err">{{ officeErr }}</div>
        <div v-else class="file-office-body" v-html="officeHtml"></div>
      </div>
      <div v-else class="file-workspace-placeholder">
        {{ meta?.message || t('filePreview.unsupported') }}
      </div>
    </template>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, defineAsyncComponent, onBeforeUnmount, onMounted, watch } from 'vue'
import { useI18n } from '../../composables/settings/useI18n'
import { apiUrl, authFetch, getAuthToken } from '../../composables/shared/apiBase'
import { isTauri } from '../../composables/app/useTransport'
import { isCsvPreviewFile } from '../../utils/csvPreview'
import {
  injectBaseHref,
  injectFragmentNavigation,
  previewReaderDir,
  rewriteHtmlPreview,
} from '../../utils/htmlPreview'
import type { PreviewTokenResponse } from '../../types/generated'
import { renderMermaidBlocks } from '../../composables/workspace/mermaidPreview'
import {
  enhanceMarkdownBlocks,
  handleMarkdownPreviewClick,
} from '../../composables/workspace/markdownEnhance'
import CsvPreview from './CsvPreview.vue'
import ImagePreview from './ImagePreview.vue'
import { isIpynbFile as isIpynbPath } from '../../utils/ipynb'
import { structuredFormatForPath } from '../../utils/structuredOutline'
import { filePreviewKind } from '../../utils/previewFileKind'
const MonacoEditor = defineAsyncComponent(() => import('./MonacoEditor.vue'))
const LogPreview = defineAsyncComponent(() => import('./LogPreview.vue'))
const IpynbPreview = defineAsyncComponent(() => import('./IpynbPreview.vue'))
const StructuredPreview = defineAsyncComponent(() => import('./StructuredPreview.vue'))
const SvgPreview = defineAsyncComponent(() => import('./SvgPreview.vue'))
const SpreadsheetPreview = defineAsyncComponent(() => import('./SpreadsheetPreview.vue'))

const { t } = useI18n()

const audioRef = ref<HTMLAudioElement | null>(null)
const rootEl = ref<HTMLElement | null>(null)
const csvShowTable = ref(true)

const props = withDefaults(
  defineProps<{
    previewLoading: boolean
    previewErr: string | null
    selectedRel: string | null
    selectedIsDir: boolean
    meta: {
      kind: string
      content?: string
      language?: string
      message?: string
      truncated?: boolean
      uri?: string
    } | null
    rawUrl: string
    showSave: boolean
    audioTitle: string
    audioSub: string
    audioTimeNow: string
    audioTimeTotal: string
    audioSeekValue: number
    audioVolValue: number
    audioPlaying: boolean
    editorDirty: boolean
    editorText: string
    canSaveEditor: boolean
    mdShowPreview: boolean
    htmlShowPreview: boolean
    markdownEditorHtml: string
    officeLoading: boolean
    officeErr: string | null
    officeHtml: string
    paneId?: string
    filePath?: string
    leafId?: string
    /** Standalone viewer mode: no editing, and workspace HTML loses same-origin. */
    readOnly?: boolean
    /** Start language-server sessions for this file. Off in detached viewers,
     *  which would otherwise steal the (root, language) session from the main
     *  editor window. */
    enableLsp?: boolean
    outlineOpen?: boolean
    outlineAvailable?: boolean
    outlinePanelId?: string
  }>(),
  {
    enableLsp: true,
    paneId: undefined,
    filePath: undefined,
    leafId: undefined,
    outlinePanelId: undefined,
  }
)

const language = computed(() => props.meta?.language || 'plaintext')
const previewKind = computed(() =>
  filePreviewKind(props.filePath, props.selectedRel, props.meta?.kind)
)
const csvFilePath = computed(() => previewKind.value.path)
const isCsvFile = computed(() => previewKind.value.isCsv)
const isSvgFile = computed(() => previewKind.value.isSvg)
const isLogFile = computed(() => previewKind.value.isLog)
const ipynbFilePath = computed(() => previewKind.value.path)
const isIpynb = computed(() => previewKind.value.isIpynb)
const structuredFilePath = computed(() => previewKind.value.path)
const structuredFormat = computed(() => previewKind.value.structuredFormat)

const htmlSandbox = computed(function computeHtmlSandbox() {
  // allow-same-origin would give workspace HTML the Dinotty origin, and with it
  // the user's authenticated API access. The read-only viewer keeps scripts so
  // chart-style documents still work, but drops same-origin, forms, popups and
  // modals.
  return props.readOnly
    ? 'allow-scripts'
    : 'allow-scripts allow-same-origin allow-forms allow-popups allow-modals'
})

/** Fallback URL when a preview token cannot be minted (see `rebuildHtmlPreview`). */
function htmlRawUrl(rel: string): string {
  const q = new URLSearchParams({ pane_id: props.paneId ?? '', path: rel })
  if (isTauri()) {
    const token = getAuthToken()
    if (token) q.set('token', token)
  }
  return apiUrl(`/api/workspace/raw?${q}`)
}

interface HtmlPreviewGrant {
  token: string
  basePath: string
}

/**
 * Token for the current HTML file, so the sandboxed frame's relative URLs
 * (static *and* script-built) can read workspace assets. The server scopes it
 * to the document's parent directory and reports the document's directory
 * separately; both are kept together here and refreshed when the file changes
 * or the token expires.
 */
let htmlToken = ''
let htmlTokenBasePath = ''
let htmlTokenFile = ''
let htmlTokenExpires = 0
/** Server-side TTL is 2 h; refresh a little early so a long-open preview keeps working. */
const HTML_TOKEN_TTL_MS = 90 * 60 * 1000

async function mintPreviewToken(filePath: string): Promise<HtmlPreviewGrant | null> {
  if (htmlToken && htmlTokenFile === filePath && Date.now() < htmlTokenExpires) {
    return { token: htmlToken, basePath: htmlTokenBasePath }
  }
  try {
    const res = await authFetch(apiUrl('/api/workspace/preview-token'), {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ pane_id: props.paneId ?? '', path: filePath }),
    })
    if (!res.ok) return null
    // `base_path` is absent on older servers, which minted a directory-scoped
    // token; an empty base reproduces their behavior.
    const body = (await res.json()) as Partial<PreviewTokenResponse>
    if (!body.token) return null
    htmlToken = body.token
    htmlTokenBasePath = body.base_path ?? ''
    htmlTokenFile = filePath
    htmlTokenExpires = Date.now() + HTML_TOKEN_TTL_MS
    return { token: htmlToken, basePath: htmlTokenBasePath }
  } catch {
    return null
  }
}

/**
 * srcdoc for the HTML preview.
 *
 * The frame is sandboxed, so it cannot authenticate its own asset requests: the
 * authenticated API answers 401 to every one of them, and script-built image
 * URLs cannot be rewritten in the source at all. The host page — which *is*
 * authenticated — mints a token scoped to the document's parent directory and
 * the document gets a `<base href>` pointing at the matching reader *with the
 * document's directory in the path*, so even `../assets/x.css` stays under the
 * token. Falls back to raw-URL rewriting when no token is available (SSH pane,
 * older server).
 */
const htmlPreviewSrcdoc = ref('')
let htmlPreviewGeneration = 0
let htmlPreviewTimer: number | undefined

async function rebuildHtmlPreview() {
  const generation = ++htmlPreviewGeneration
  if (props.meta?.kind !== 'html' || !props.htmlShowPreview) {
    htmlPreviewSrcdoc.value = ''
    return
  }
  const html = props.editorText
  const filePath = csvFilePath.value
  if (!html || !filePath) {
    htmlPreviewSrcdoc.value = injectFragmentNavigation(html)
    return
  }
  const grant = await mintPreviewToken(filePath)
  if (generation !== htmlPreviewGeneration) return
  if (!grant) {
    htmlPreviewSrcdoc.value = injectFragmentNavigation(
      rewriteHtmlPreview(html, filePath, htmlRawUrl)
    )
    return
  }
  // Absolute (not root-relative): an `about:srcdoc` document inherits the
  // parent's base URL, and relying on that inheritance to resolve the preview
  // reader would be a subtle thing to break. The document's directory goes
  // after the token so `../` cannot strip it from the URL.
  const reader = `/preview-ws/${grant.token}/${previewReaderDir(grant.basePath)}`
  const base = new URL(apiUrl(reader), window.location.href).href
  htmlPreviewSrcdoc.value = injectFragmentNavigation(injectBaseHref(html, base))
}

watch(
  () => [props.meta?.kind, props.editorText, csvFilePath.value, props.htmlShowPreview] as const,
  function scheduleHtmlPreview() {
    window.clearTimeout(htmlPreviewTimer)
    // Debounced: a rebuild re-parses and re-serializes the whole document, and
    // typing in the source pane would otherwise do that on every keystroke.
    htmlPreviewTimer = window.setTimeout(() => void rebuildHtmlPreview(), 150)
  },
  { immediate: true }
)

onBeforeUnmount(function cancelHtmlPreview() {
  window.clearTimeout(htmlPreviewTimer)
})

watch(csvFilePath, function resetCsvViewForFile() {
  // 步骤1：选择新文件时恢复默认的表格视图。
  csvShowTable.value = true
})

function showCsvSource() {
  // 步骤1：切换到现有的 Monaco 源码视图。
  csvShowTable.value = false
}

function showCsvTable() {
  // 步骤1：切回 CSV 表格视图。
  csvShowTable.value = true
}

// Mermaid/code/math placeholders are inert until the DOM exists, so enhance
// them after v-html has committed (and again whenever the preview toggles on).
const mdPreviewEl = ref<HTMLElement | null>(null)

// The outline overlay lives in EditorPane, outside this scroll container.
defineExpose({ audioRef, scrollEl: rootEl, mdPreviewEl })

function renderPreviewEnhancements() {
  const container = mdPreviewEl.value
  if (!container || props.meta?.kind !== 'markdown' || !props.mdShowPreview) return
  void renderMermaidBlocks(container, { errorLabel: t('filePreview.mermaidError') })
  void enhanceMarkdownBlocks(container, {
    copyLabel: t('filePreview.copyCode'),
    copiedLabel: t('filePreview.copied'),
  })
}

function onMarkdownPreviewClick(event: MouseEvent) {
  handleMarkdownPreviewClick(event, {
    copyLabel: t('filePreview.copyCode'),
    copiedLabel: t('filePreview.copied'),
  })
}

watch(
  () => [props.markdownEditorHtml, props.mdShowPreview, props.meta?.kind] as const,
  renderPreviewEnhancements,
  { flush: 'post' }
)

onMounted(renderPreviewEnhancements)

defineEmits<{
  audioTimeUpdate: [e: Event]
  audioLoadedMetadata: [e: Event]
  audioEnded: [e: Event]
  audioSeekInput: [e: Event]
  seekAudio: [delta: number]
  toggleAudio: []
  audioVolumeInput: [e: Event]
  'update:mdShowPreview': [value: boolean]
  'update:htmlShowPreview': [value: boolean]
  saveEditor: []
  'update:editorText': [value: string]
  'toggle-outline': []
  'selection-change': [payload: { text: string; rect: DOMRect | null }]
}>()
</script>

<style scoped src="./FilePreviewContent.css"></style>
