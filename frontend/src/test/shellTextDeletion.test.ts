import { describe, expect, it } from 'vitest'
import { textDeletionRange } from '../utils/shell'

describe('textDeletionRange', () => {
  it('deletes an explicit selection', () => {
    expect(textDeletionRange('abcdef', 1, 4)).toEqual({ start: 1, end: 4 })
  })

  it('deletes a trailing quoted path as one unit', () => {
    const value = "run 'my dir/file.txt'"
    expect(textDeletionRange(value, value.length, value.length)).toEqual({
      start: 3,
      end: value.length,
    })
  })

  it('deletes to the start of the logical line at a line end', () => {
    const value = 'first\nsecond'
    expect(textDeletionRange(value, value.length, value.length)).toEqual({
      start: 6,
      end: value.length,
    })
  })

  it('deletes one character at an empty line', () => {
    expect(textDeletionRange('abc\n', 4, 4)).toEqual({ start: 3, end: 4 })
  })

  it('does nothing at the start of the input', () => {
    expect(textDeletionRange('abc', 0, 0)).toEqual({ start: 0, end: 0 })
  })
})
