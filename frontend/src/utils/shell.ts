export function shellEscapePath(path: string): string {
  return /[\s'"\\()&;|<>$!`{}[\]#?*~]/.test(path) ? `'${path.replace(/'/g, "'\\''")}'` : path
}

export function trailingPathDeleteLen(text: string): number {
  if (!text) return 0
  const end = text.length
  if (text[end - 1] === "'") {
    let i = end - 2
    while (i >= 0) {
      if (text[i] === "'" && (i === 0 || /\s/.test(text[i - 1]))) break
      i--
    }
    if (i >= 0 && text[i] === "'") {
      let start = i
      if (start > 0 && text[start - 1] === ' ') start -= 1
      return end - start
    }
    return 0
  }
  let i = end - 1
  while (i >= 0 && !/\s/.test(text[i])) i--
  const token = text.slice(i + 1, end)
  if (!token) return 0
  if (!(token.includes('/') || token.startsWith('~'))) return 0
  let start = i + 1
  if (start > 0 && text[start - 1] === ' ') start -= 1
  return end - start
}

/** Range the mobile keyboard's delete button should remove, or an empty range. */
export function textDeletionRange(
  value: string,
  start: number,
  end: number
): { start: number; end: number } {
  if (start !== end) return { start, end }

  const caret = start
  const before = value.slice(0, caret)
  const pathLen = trailingPathDeleteLen(before)
  if (pathLen > 0) return { start: caret - pathLen, end: caret }

  const lineStart = value.lastIndexOf('\n', caret - 1) + 1
  if (lineStart < caret) return { start: lineStart, end: caret }
  if (caret > 0) return { start: caret - 1, end: caret }
  return { start: caret, end: caret }
}
