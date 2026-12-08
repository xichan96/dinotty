import { describe, expect, it } from 'vitest'
import { filePreviewKind } from '../utils/previewFileKind'

describe('filePreviewKind', () => {
  it('derives viewers from the path', () => {
    expect(filePreviewKind('a/b.csv', null, 'text')).toMatchObject({ isCsv: true, path: 'a/b.csv' })
    expect(filePreviewKind(undefined, 'x/logo.SVG', 'text')).toMatchObject({ isSvg: true })
    expect(filePreviewKind('run.log', undefined, 'text')).toMatchObject({ isLog: true })
    expect(filePreviewKind('nb.ipynb', undefined, 'text')).toMatchObject({ isIpynb: true })
  })

  it('only offers the structured view for generic text files', () => {
    expect(filePreviewKind('data.json', undefined, 'text').structuredFormat).not.toBeNull()
    expect(filePreviewKind('data.json', undefined, 'image').structuredFormat).toBeNull()
    expect(filePreviewKind('run.log', undefined, 'text').structuredFormat).toBeNull()
    expect(filePreviewKind('data.csv', undefined, 'text').structuredFormat).toBeNull()
    expect(filePreviewKind('nb.ipynb', undefined, 'text').structuredFormat).toBeNull()
  })

  it('prefers the explicit file path over the navigator selection', () => {
    expect(filePreviewKind('chosen.ts', 'selected.ts', 'text').path).toBe('chosen.ts')
    expect(filePreviewKind('', 'selected.ts', 'text').path).toBe('selected.ts')
  })
})
