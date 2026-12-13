import { describe, expect, it } from 'vitest'
import { Braces, FileText, Terminal } from 'lucide-vue-next'
import { resolvePluginIcon } from '../utils/pluginIcons'

describe('resolvePluginIcon', () => {
  it('maps known identifiers to host icons', () => {
    expect(resolvePluginIcon('terminal')).toBe(Terminal)
    expect(resolvePluginIcon('braces')).toBe(Braces)
    expect(resolvePluginIcon('file_text')).toBe(FileText)
  })

  it('normalizes case and surrounding whitespace', () => {
    expect(resolvePluginIcon('  TERMINAL ')).toBe(Terminal)
    expect(resolvePluginIcon('File Text')).toBe(FileText)
  })

  it('returns null for unknown or missing identifiers', () => {
    expect(resolvePluginIcon('not-a-real-icon')).toBeNull()
    expect(resolvePluginIcon('')).toBeNull()
    expect(resolvePluginIcon(undefined)).toBeNull()
    expect(resolvePluginIcon(null)).toBeNull()
  })
})
