// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import { renderMarkdownPreview, useFileEditor } from '../composables/workspace/useFileEditor'

function preview(source: string) {
  return renderMarkdownPreview(source, 'guide.md', 'pane')
}

describe('Markdown front matter', () => {
  it('hides metadata and still sanitizes the document body', async () => {
    const html = await preview(
      '---\ntitle: Demo\ntags: [one, two]\n---\n# Setup\n\n<script>bad()</script>'
    )
    expect(html.trim()).toBe('<h1>Setup</h1>')
  })

  it('recognizes a BOM, CRLF and a YAML end marker at EOF', async () => {
    expect(await preview('\uFEFF---\r\ntitle: Demo\r\n...')).toBe('')
  })

  it.each([
    ['---\ntitle: unfinished', 'title: unfinished'],
    ['---\ntitle: [broken\n---', 'title: [broken'],
    ['---\nordinary paragraph\n---', 'ordinary paragraph'],
    ['# Intro\n\n---\ntitle: later\n---', 'title: later'],
    ['~~~yaml\n---\ntitle: example\n---\n~~~', 'title: example'],
  ])('keeps non-metadata content visible in %s', async (source, expected) => {
    const html = await preview(source)
    expect(html).toContain(expected)
  })

  it('keeps the original buffer and outline line numbers in the editor', async () => {
    const editor = useFileEditor({
      paneId: () => 'pane',
      selectedRel: ref('guide.md'),
      selectedIsDir: ref(false),
      meta: ref({ kind: 'markdown' }),
    })
    const source = '---\r\n# Setup\r\ntitle: Demo\r\n---\r\n\r\n# Setup\r\n'
    editor.editorText.value = source
    await vi.waitFor(() => expect(editor.markdownOutlineSource.value).toBe(source), {
      timeout: 3000,
    })
    expect(editor.editorText.value).toBe(source)
    expect(editor.markdownEditorHtml.value.trim()).toBe('<h1>Setup</h1>')
    expect(editor.markdownOutline.value).toEqual([
      expect.objectContaining({ anchor: 'setup', line: 6 }),
    ])
  })
})
