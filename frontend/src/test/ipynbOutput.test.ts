// @vitest-environment jsdom
import { describe, expect, it } from 'vitest'
import {
  canExpandOutput,
  escapeHtml,
  highlightLanguage,
  isHtmlOutput,
  isRasterImage,
  outputDisplayText,
  outputKey,
} from '../utils/ipynbOutput'
import type { IpynbOutput } from '../utils/ipynb'

const output = (mime: string, text: string): IpynbOutput =>
  ({ kind: 'stream', mime, text, bundle: {} }) as IpynbOutput

const display = (mime: string, data: string): IpynbOutput =>
  ({ kind: 'display', mime, data, bundle: { 'text/plain': data } }) as IpynbOutput

describe('ipynbOutput', () => {
  it('maps language aliases and unknown names to highlight.js ids', () => {
    expect(highlightLanguage('Python3')).toBe('python')
    expect(highlightLanguage('js')).toBe('javascript')
    expect(highlightLanguage('sh')).toBe('bash')
    expect(highlightLanguage('text/plain')).toBe('text/plain')
    expect(highlightLanguage('  ')).toBe('')
    expect(highlightLanguage(undefined)).toBe('')
  })

  it('escapes HTML and keys outputs by cell/index', () => {
    expect(escapeHtml('<b>&</b>')).toBe('&lt;b&gt;&amp;&lt;/b&gt;')
    expect(outputKey(2, 3)).toBe('2:3')
  })

  it('classifies raster and html outputs', () => {
    expect(isRasterImage(output('image/png', ''))).toBe(true)
    expect(isRasterImage(output('image/jpeg', ''))).toBe(true)
    expect(isRasterImage(output('image/svg+xml', ''))).toBe(false)
    expect(isHtmlOutput(output('text/html', ''))).toBe(true)
    expect(isHtmlOutput(output('image/svg+xml', ''))).toBe(true)
    expect(isHtmlOutput(output('text/plain', ''))).toBe(false)
  })

  it('expands long or many-line text outputs, but never images', () => {
    expect(canExpandOutput(output('image/png', 'x'.repeat(5000)))).toBe(false)
    expect(canExpandOutput(output('text/plain', 'x'.repeat(5000)))).toBe(true)
    expect(canExpandOutput(output('text/plain', Array(20).fill('x').join('\n')))).toBe(true)
    expect(canExpandOutput(output('text/plain', 'short'))).toBe(false)
  })

  it('shows fallback text for HTML outputs', () => {
    expect(outputDisplayText(display('text/html', 'hello'))).toBe('hello')
  })
})
