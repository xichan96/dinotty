// @vitest-environment jsdom
/**
 * The two places that read Office documents, against the real parser and real
 * files. The other tests of these paths mock the parser, so they say nothing
 * about the library: a new major of it can change what the nodes look like
 * and nothing would fail. These tests would.
 *
 * The files under `src/test/fixtures/office` are small and made by hand: a
 * document with a heading, paragraphs, a bulleted list and a table; a workbook
 * with one sheet of text and a number; a presentation with one slide.
 */
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { afterEach, describe, expect, it, vi } from 'vitest'

vi.mock('../composables/shared/apiBase', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../composables/shared/apiBase')>()
  return { ...actual, authFetch: vi.fn() }
})

import { parseOffice } from 'officeparser'
import { authFetch } from '../composables/shared/apiBase'
import { useOfficePreview } from '../composables/workspace/useOfficePreview'
import { buildSpreadsheet } from '../utils/spreadsheet'

const authFetchMock = vi.mocked(authFetch)

/** Serves the file at `path` as the body of the next request, and returns its bytes. */
function serve(path: string): ArrayBuffer {
  const bytes = readFileSync(path)
  // Built with the constructor of this realm: the jsdom one differs from
  // Node's, and the parser tells an ArrayBuffer by `instanceof`.
  const body = new ArrayBuffer(bytes.byteLength)
  new Uint8Array(body).set(bytes)
  authFetchMock.mockResolvedValue({
    ok: true,
    arrayBuffer: async () => body.slice(0),
  } as Response)
  return body
}

function sample(name: string): ArrayBuffer {
  return serve(resolve(process.cwd(), 'src/test/fixtures/office', name))
}

afterEach(function resetMocks() {
  authFetchMock.mockReset()
})

describe('officeparser, on real files', function officeParserSuite() {
  it('renders a document as headings, paragraphs and a table', async function rendersDocument() {
    sample('sample.docx')
    const office = useOfficePreview({ paneId: () => 'pane' })

    await office.loadOfficePreview('sample.docx')

    expect(office.officeErr.value).toBe('')
    const html = office.officeHtml.value
    expect(html).toContain('<h1>Report title</h1>')
    expect(html).toContain('<p>A plain paragraph of text.</p>')
    expect(html).toContain('<p>First bullet</p>')
    for (const cell of ['Key', 'Value', 'Rows', '2']) {
      expect(html).toContain(`<td>${cell}</td>`)
    }
  })

  it('renders the text of the slides of a presentation', async function rendersSlides() {
    sample('sample.pptx')
    const office = useOfficePreview({ paneId: () => 'pane' })

    await office.loadOfficePreview('sample.pptx')

    expect(office.officeErr.value).toBe('')
    expect(office.officeHtml.value).toContain('<p>Slide one title</p>')
  })

  it('puts the cells of a workbook where their references say', async function buildsGrid() {
    const ast = await parseOffice(sample('sample.xlsx'), { includeRawContent: true })

    const data = buildSpreadsheet(ast)

    expect(data.truncated).toBe(false)
    expect(data.sheets.map((sheet) => sheet.name)).toEqual(['People'])
    // The second cell of the second row is B2: one column to the right of the first.
    expect(data.sheets[0]?.rows).toEqual([
      ['Name', 'Age'],
      ['Ada', '36'],
    ])
  })

  it('reports a file that is no Office document as unsupported', async function rejectsGarbage() {
    serve(resolve(process.cwd(), 'package.json'))
    const office = useOfficePreview({ paneId: () => 'pane' })

    await office.loadOfficePreview('package.json')

    expect(office.officeErr.value).toBe('unsupported')
    expect(office.officeHtml.value).toBe('')
  })
})
