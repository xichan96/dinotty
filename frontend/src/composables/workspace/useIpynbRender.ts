import { nextTick, onBeforeUnmount, ref, watch, type Ref } from 'vue'
import type { ComponentPublicInstance } from 'vue'
import { useI18n } from '../settings/useI18n'
import { getDOMPurify, getMarked, rewriteImageSrcs } from './useFileEditor'
import { enhanceMarkdownBlocks, handleMarkdownPreviewClick, loadHighlight } from './markdownEnhance'
import { mimeText, type IpynbParseResult } from '../../utils/ipynb'
import { escapeHtml, highlightLanguage, outputKey } from '../../utils/ipynbOutput'

export interface IpynbRenderOptions {
  activeTab: Ref<'notebook' | 'source'>
  parsed: Ref<IpynbParseResult>
  filePath: () => string
  paneId: () => string
}

/**
 * Renders the notebook's markdown, code and html-output sinks.
 *
 * Every HTML string assigned to `v-html` has been through DOMPurify; code goes
 * through highlight.js (which escapes its input) or `esc()`.
 */
export function useIpynbRender(options: IpynbRenderOptions) {
  const { t } = useI18n()
  const { activeTab, parsed } = options

  const markdownHtml = ref<Record<number, string>>({})
  const codeHtml = ref<Record<number, string>>({})
  const outputHtml = ref<Record<string, string>>({})

  /** The zone that markdown cells are rendered into, by cell index. */
  const markdownContainers = new Map<number, HTMLElement>()

  function setMarkdownContainer(
    index: number,
    element: Element | ComponentPublicInstance | null
  ): void {
    if (typeof HTMLElement !== 'undefined' && element instanceof HTMLElement) {
      markdownContainers.set(index, element)
    } else {
      markdownContainers.delete(index)
    }
  }

  function onPreviewClick(event: MouseEvent): void {
    handleMarkdownPreviewClick(event, {
      copyLabel: t('filePreview.copyCode'),
      copiedLabel: t('filePreview.copied'),
    })
  }

  async function enhanceRenderedMarkdown(): Promise<void> {
    if (activeTab.value !== 'notebook') return
    const containers = Array.from(markdownContainers.values())
    await Promise.all(
      containers.map((container) =>
        enhanceMarkdownBlocks(container, {
          copyLabel: t('filePreview.copyCode'),
          copiedLabel: t('filePreview.copied'),
        })
      )
    )
  }

  watch(markdownHtml, () => void enhanceRenderedMarkdown(), { flush: 'post' })

  let prepareSequence = 0

  /** Render markdown, highlight code, and sanitize html outputs. */
  async function prepare(): Promise<void> {
    if (activeTab.value !== 'notebook') return
    const sequence = ++prepareSequence
    const result = parsed.value
    const markdownIndexes: number[] = []
    const codeIndexes: number[] = []
    const htmlOutputs: Array<{ key: string; mime: string; payload: string }> = []

    result.cells.forEach((cell, index) => {
      if (cell.type === 'markdown') markdownIndexes.push(index)
      if (cell.type === 'code') codeIndexes.push(index)
      cell.outputs.forEach((output, outputIndex) => {
        if (output.mime !== 'text/html' && output.mime !== 'image/svg+xml') return
        htmlOutputs.push({
          key: outputKey(index, outputIndex),
          mime: output.mime,
          payload: mimeText(output.data),
        })
      })
    })

    markdownHtml.value = {}
    codeHtml.value = {}
    outputHtml.value = {}

    const [purifier, markedModule, highlighter] = await Promise.all([
      markdownIndexes.length > 0 || codeIndexes.length > 0 || htmlOutputs.length > 0
        ? getDOMPurify().catch(() => null)
        : Promise.resolve(null),
      markdownIndexes.length > 0 ? getMarked().catch(() => null) : Promise.resolve(null),
      codeIndexes.length > 0 ? loadHighlight().catch(() => null) : Promise.resolve(null),
    ])
    if (sequence !== prepareSequence) return

    const nextMarkdown: Record<number, string> = {}
    if (purifier) {
      for (const index of markdownIndexes) {
        const source = result.cells[index].source
        let html = ''
        if (markedModule) {
          try {
            html = markedModule.parse(source, { async: false }) as string
          } catch {
            html = ''
          }
        }
        if (!html) html = `<pre>${escapeHtml(source)}</pre>`
        html = rewriteImageSrcs(html, options.filePath(), options.paneId())
        nextMarkdown[index] = purifier.default.sanitize(html)
      }
    }

    const nextCode: Record<number, string> = {}
    for (const index of codeIndexes) {
      const cell = result.cells[index]
      const language = highlightLanguage(cell.language)
      let html: string | null = null
      if (highlighter && language && highlighter.getLanguage(language)) {
        try {
          html = highlighter.highlight(cell.source, {
            language,
            ignoreIllegals: true,
          }).value
        } catch {
          html = null
        }
      }
      // highlight.js escapes its input; DOMPurify is still applied so every
      // `v-html` sink goes through the same sanitizer.
      const rendered = html ?? escapeHtml(cell.source)
      nextCode[index] = purifier ? purifier.default.sanitize(rendered) : rendered
    }

    const nextOutputHtml: Record<string, string> = {}
    if (purifier) {
      for (const item of htmlOutputs) {
        // SVG only: notebook SVGs are static figures, so filter primitives are
        // unnecessary attack surface for the sanitizer to permit.
        const config = item.mime === 'image/svg+xml' ? { USE_PROFILES: { svg: true } } : undefined
        nextOutputHtml[item.key] = purifier.default.sanitize(item.payload, config)
      }
    }

    if (sequence !== prepareSequence) return
    markdownHtml.value = nextMarkdown
    codeHtml.value = nextCode
    outputHtml.value = nextOutputHtml
    await nextTick()
    await enhanceRenderedMarkdown()
  }

  watch(
    // Parse only while the notebook view is visible: the Source tab edits a
    // potentially large JSON buffer, and re-parsing on every keystroke is wasted.
    () => [activeTab.value, activeTab.value === 'notebook' ? parsed.value : null] as const,
    () => void prepare(),
    { immediate: true, flush: 'post' }
  )

  onBeforeUnmount(() => {
    prepareSequence += 1
    markdownContainers.clear()
  })

  /** The file changed: drop the DOM zones the old cells were rendered into. */
  function clearRender(): void {
    markdownContainers.clear()
  }

  return {
    markdownHtml,
    codeHtml,
    outputHtml,
    setMarkdownContainer,
    onPreviewClick,
    clearRender,
  }
}
