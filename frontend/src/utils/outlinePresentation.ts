// Presentation mapping for outline rows: kind badge, icon glyph, search
// highlighting and the trailing metadata label. Pure functions so the panel
// keeps only structure/scroll state.
import type { OutlineItem } from '../types/outline'

export function iconText(item: OutlineItem): string {
  if (item.kind === 'heading') return `H${item.level ?? 1}`
  switch (item.kind) {
    case 'interface':
      return '<>'
    case 'class':
      return 'C'
    case 'function':
    case 'method':
      return 'ƒ'
    case 'property':
      return '•'
    case 'const':
      return 'c'
    case 'type':
      return 'T'
    case 'object':
      return '{}'
    case 'array':
      return '[]'
    default:
      return '·'
  }
}

export function iconClass(item: OutlineItem): string {
  if (item.kind === 'heading') return 'hbadge'
  if (item.kind === 'function' || item.kind === 'method') return 'kind-fn'
  if (item.kind === 'object' || item.kind === 'property') return `kind-${item.kind}`
  if (item.kind === 'array') return 'kind-array'
  if (item.kind === 'scalar') return 'kind-leaf'
  return `kind-${item.kind}`
}

export interface LabelSegment {
  text: string
  match: boolean
}

/** Split a label into literal/match segments for the active filter. */
export function labelSegments(label: string, needle: string): LabelSegment[] {
  if (!needle) return [{ text: label, match: false }]
  const lower = label.toLowerCase()
  const target = needle.toLowerCase()
  const parts: LabelSegment[] = []
  let cursor = 0
  let at = lower.indexOf(target)
  while (at >= 0) {
    if (at > cursor) parts.push({ text: label.slice(cursor, at), match: false })
    parts.push({ text: label.slice(at, at + target.length), match: true })
    cursor = at + target.length
    at = lower.indexOf(target, cursor)
  }
  if (cursor < label.length) parts.push({ text: label.slice(cursor), match: false })
  return parts
}

/** Structured outlines show the symbol signature; line outlines show a line. */
export function metaFor(item: OutlineItem, structured: boolean): string {
  if (structured) return item.value ?? ''
  return String(item.line)
}
