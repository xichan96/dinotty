import { describe, expect, it } from 'vitest'
import { apiErrorFromResponse, errorDetail, errorPermissions } from '../utils/apiError'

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

describe('errorPermissions', () => {
  it('reads the permission list from the envelope details', () => {
    expect(
      errorPermissions({
        error: {
          code: 'native_permissions_required',
          message: 'native permissions require approval',
          details: { permissions: ['exec', 'spawn'] },
        },
      })
    ).toEqual(['exec', 'spawn'])
  })

  it('still reads the top-level list an older server sends', () => {
    expect(
      errorPermissions({ error: 'native permissions require approval', permissions: ['exec'] })
    ).toEqual(['exec'])
  })

  it('returns null when there is no list', () => {
    expect(errorPermissions(null)).toBeNull()
    expect(errorPermissions({ error: { code: 'x' } })).toBeNull()
    expect(errorPermissions({ permissions: 'exec' })).toBeNull()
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
