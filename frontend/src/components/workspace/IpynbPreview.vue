<template>
  <div class="ipynb-preview">
    <div class="ipynb-toolbar">
      <span v-if="editorDirty" class="ipynb-dirty">{{ t('filePreview.modified') }}</span>
      <button
        type="button"
        class="ipynb-tab"
        :class="{ active: activeTab === 'notebook' }"
        data-testid="ipynb-notebook-tab"
        :aria-pressed="activeTab === 'notebook'"
        @click="activeTab = 'notebook'"
      >
        {{ t('ipynb.notebook') }}
      </button>
      <button
        type="button"
        class="ipynb-tab"
        :class="{ active: activeTab === 'source' }"
        data-testid="ipynb-source-tab"
        :aria-pressed="activeTab === 'source'"
        @click="activeTab = 'source'"
      >
        {{ t('ipynb.source') }}
      </button>
      <span class="ipynb-spacer"></span>
      <button
        v-if="showSave"
        type="button"
        class="ipynb-save"
        :disabled="!canSaveEditor"
        @click="emit('saveEditor')"
      >
        {{ t('filePreview.save') }}
      </button>
    </div>

    <div v-if="truncatedBannerVisible" class="ipynb-banner" role="status">
      {{ activeTab === 'notebook' && fullLoading ? t('ipynb.loadingFull') : t('ipynb.truncated') }}
    </div>
    <div v-if="fullError && activeTab === 'notebook'" class="ipynb-banner error" role="alert">
      {{ t('ipynb.fullLoadFailed') }}
    </div>

    <div v-if="activeTab === 'notebook'" ref="notebookEl" class="ipynb-notebook">
      <div v-if="parsed.status === 'unsupported-version'" class="ipynb-placeholder error">
        <div>{{ t('ipynb.unsupportedVersion', { version: parsed.version ?? '' }) }}</div>
        <div class="ipynb-error-detail">{{ parsed.error }}</div>
      </div>
      <div v-else-if="parsed.error" class="ipynb-placeholder error">
        <div>{{ t('ipynb.parseError') }}</div>
        <div class="ipynb-error-detail">{{ parsed.error }}</div>
      </div>
      <div v-else-if="parsed.cells.length === 0" class="ipynb-placeholder">
        {{ t('ipynb.empty') }}
      </div>
      <template v-else>
        <section
          v-for="(cell, cellIndex) in parsed.cells"
          :key="cellIndex"
          class="ipynb-cell"
          :class="`ipynb-cell-${cell.type}`"
          :data-cell-type="cell.type"
        >
          <div
            v-if="cell.type === 'markdown' && cell.source.trim()"
            :ref="(el) => setMarkdownContainer(cellIndex, el)"
            class="ipynb-markdown"
            @click="onPreviewClick"
            v-html="markdownHtml[cellIndex] ?? ''"
          ></div>

          <div v-else-if="cell.type === 'code'" class="ipynb-code">
            <div class="ipynb-code-head">
              <span class="ipynb-lang">{{ codeLabel(cell) }}</span>
              <span
                v-if="cell.executionCount !== null && cell.executionCount !== undefined"
                class="ipynb-exec"
              >
                In [{{ cell.executionCount }}]
              </span>
            </div>
            <pre
              class="ipynb-code-body"
            ><code class="hljs" v-html="codeHtml[cellIndex] ?? escapeHtml(cell.source)"></code></pre>
          </div>

          <pre v-else-if="cell.type === 'raw' && cell.source.trim()" class="ipynb-raw">{{
            cell.source
          }}</pre>

          <div
            v-for="(output, outputIndex) in cell.outputs"
            :key="outputIndex"
            class="ipynb-output"
            :class="{ stderr: output.stream === 'stderr', 'is-error': output.kind === 'error' }"
          >
            <div v-if="isRasterImage(output)" class="ipynb-output-image-wrap">
              <img
                class="ipynb-output-image"
                :src="imageDataUrl(output) ?? ''"
                :alt="t('ipynb.imageOutput')"
                loading="lazy"
              />
            </div>
            <div
              v-else
              class="ipynb-output-body"
              :class="{
                'is-collapsed':
                  !isOutputExpanded(outputKey(cellIndex, outputIndex)) && canExpandOutput(output),
              }"
            >
              <div
                v-if="isHtmlOutput(output) && outputHtml[outputKey(cellIndex, outputIndex)]"
                class="ipynb-output-html"
                v-html="outputHtml[outputKey(cellIndex, outputIndex)]"
              ></div>
              <pre v-else class="ipynb-output-text">{{ outputDisplayText(output) }}</pre>
            </div>
            <button
              v-if="canExpandOutput(output)"
              type="button"
              class="ipynb-output-toggle"
              @click="toggleOutput(outputKey(cellIndex, outputIndex))"
            >
              {{
                isOutputExpanded(outputKey(cellIndex, outputIndex))
                  ? t('ipynb.collapseOutput')
                  : t('ipynb.expandOutput')
              }}
            </button>
          </div>
        </section>
      </template>
    </div>

    <MonacoEditor
      v-else
      :model-value="editorText"
      language="json"
      :readonly="readOnly || truncated"
      :file-path="filePath"
      :pane-id="paneId"
      :leaf-id="leafId"
      @update:model-value="emit('update:editorText', $event)"
      @save="emit('saveEditor')"
      @selection-change="(payload) => emit('selection-change', payload)"
    />
  </div>
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import { useI18n } from '../../composables/settings/useI18n'
import { authFetch } from '../../composables/shared/apiBase'
import { useIpynbRender } from '../../composables/workspace/useIpynbRender'
import { IPYNB_MAX_FULL_BYTES, imageDataUrl, parseIpynb, type IpynbCell } from '../../utils/ipynb'
import {
  canExpandOutput,
  escapeHtml,
  isHtmlOutput,
  isRasterImage,
  outputDisplayText,
  outputKey,
} from '../../utils/ipynbOutput'

const MonacoEditor = defineAsyncComponent(() => import('./MonacoEditor.vue'))

const props = withDefaults(
  defineProps<{
    content: string
    filePath: string
    rawUrl?: string
    truncated?: boolean
    paneId?: string
    leafId?: string
    showSave?: boolean
    editorText?: string
    editorDirty?: boolean
    canSaveEditor?: boolean
    readOnly?: boolean
  }>(),
  {
    rawUrl: '',
    truncated: false,
    paneId: '',
    leafId: undefined,
    showSave: false,
    editorText: '',
    editorDirty: false,
    canSaveEditor: false,
    readOnly: false,
  }
)

const emit = defineEmits<{
  'update:editorText': [value: string]
  saveEditor: []
  'selection-change': [payload: { text: string; rect: DOMRect | null }]
}>()

const { t } = useI18n()

const activeTab = ref<'notebook' | 'source'>('notebook')
const notebookEl = ref<HTMLElement | null>(null)
const fullText = ref<string | null>(null)
const fullLoading = ref(false)
const fullError = ref(false)

const expandedOutputs = ref<Record<string, boolean>>({})

const sourceText = computed(() => props.editorText || props.content)
// The full-file fetch wins once it lands: the metadata preview is cut at
// 512 KB, which is not valid JSON for most real notebooks.
const notebookText = computed(() => fullText.value ?? sourceText.value)
const parsed = computed(() => parseIpynb(notebookText.value))

const truncatedBannerVisible = computed(
  () => props.truncated && (activeTab.value === 'source' || !fullText.value)
)

const { markdownHtml, codeHtml, outputHtml, setMarkdownContainer, onPreviewClick, clearRender } =
  useIpynbRender({
    activeTab,
    parsed,
    filePath: () => props.filePath,
    paneId: () => props.paneId,
  })

let fullLoadToken = 0

async function readCapped(response: Response): Promise<string> {
  const rawLength = response.headers?.get?.('content-length')
  const declared = rawLength ? Number(rawLength) : Number.NaN
  if (Number.isFinite(declared) && declared > IPYNB_MAX_FULL_BYTES) {
    throw new Error('notebook exceeds the full-preview size cap')
  }
  if (typeof response.arrayBuffer === 'function') {
    const buffer = await response.arrayBuffer()
    if (buffer.byteLength > IPYNB_MAX_FULL_BYTES) {
      throw new Error('notebook exceeds the full-preview size cap')
    }
    return new TextDecoder('utf-8').decode(buffer)
  }
  const text = await response.text()
  if (new TextEncoder().encode(text).byteLength > IPYNB_MAX_FULL_BYTES) {
    throw new Error('notebook exceeds the full-preview size cap')
  }
  return text
}

/** One attempt per file: truncated metadata content cannot be parsed as JSON. */
async function loadFullNotebook(): Promise<void> {
  if (!props.truncated || !props.rawUrl) return
  const token = ++fullLoadToken
  fullLoading.value = true
  fullError.value = false
  try {
    const response = await authFetch(props.rawUrl)
    if (token !== fullLoadToken) return
    if (!response.ok) throw new Error(`HTTP ${response.status}`)
    const text = await readCapped(response)
    if (token !== fullLoadToken) return
    fullText.value = text
  } catch {
    if (token === fullLoadToken) fullError.value = true
  } finally {
    if (token === fullLoadToken) fullLoading.value = false
  }
}

watch(
  () => [props.filePath, props.truncated, props.rawUrl] as const,
  () => {
    fullLoadToken += 1
    fullText.value = null
    fullError.value = false
    fullLoading.value = false
    clearRender()
    expandedOutputs.value = {}
    void loadFullNotebook()
  },
  { immediate: true }
)

watch(
  () => props.filePath,
  () => {
    activeTab.value = 'notebook'
    notebookEl.value?.scrollTo?.({ top: 0 })
  }
)

function codeLabel(cell: IpynbCell): string {
  return cell.language?.trim() || t('ipynb.codeCell')
}

function isOutputExpanded(key: string): boolean {
  return expandedOutputs.value[key] === true
}

function toggleOutput(key: string): void {
  expandedOutputs.value = { ...expandedOutputs.value, [key]: !expandedOutputs.value[key] }
}
</script>

<style scoped src="./IpynbPreview.css"></style>
