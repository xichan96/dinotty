import { describe, expect, it } from 'vitest'
import { apiErrorFromResponse, errorDetail } from '../utils/apiError'

describe('errorDetail', () => {
  it('reads the older bare-string error body', () => {
    expect(errorDetail({ error: 'not found' })).toBe('not found')
  })

  it('reads the shared error envelope', () => {
    expect(
      errorDetail({
        error: { code: 'outside_workspace', message: 'path is outside the workspace' },
      })
    ).toBe('path is outside the workspace')
  })

  it('returns undefined for bodies it does not recognise', () => {
    expect(errorDetail(null)).toBeUndefined()
    expect(errorDetail('<html>bad gateway</html>')).toBeUndefined()
    expect(errorDetail({ ok: false })).toBeUndefined()
    expect(errorDetail({ error: { code: 'x' } })).toBeUndefined()
  })
})

describe('apiErrorFromResponse', () => {
  it('keeps the envelope code and message', async () => {
    const response = new Response(
      JSON.stringify({ error: { code: 'tab_not_found', message: 'tab not found' } }),
      { status: 404 }
    )

    const error = await apiErrorFromResponse(response, 'close tab failed')

    expect(error.status).toBe(404)
    expect(error.code).toBe('tab_not_found')
    expect(error.message).toBe('close tab failed: tab not found (HTTP 404)')
  })
})
