import { describe, expect, it } from 'vitest'
import { randomId } from '../utils/id'

describe('randomId', () => {
  it('is a v4 UUID', () => {
    expect(randomId()).toMatch(
      /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/
    )
  })

  it('does not repeat', () => {
    const seen = new Set(Array.from({ length: 100 }, () => randomId()))
    expect(seen.size).toBe(100)
  })
})
