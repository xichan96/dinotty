import { describe, expect, it, vi } from 'vitest'

const authFetch = vi.fn()

vi.mock('../composables/shared/apiBase', () => ({
  getApiBase: vi.fn(async () => ''),
  apiUrl: (path: string) => path,
  authFetch: (...args: unknown[]) => authFetch(...args),
}))

import { useOpenApiTest } from '../composables/system/useOpenApiTest'

describe('the OpenAPI test result', () => {
  it('shows the message from the shared error envelope', async () => {
    authFetch.mockResolvedValue(
      new Response(
        JSON.stringify({ error: { code: 'open_api_disabled', message: 'open_api is disabled' } }),
        { status: 403 }
      )
    )
    const api = useOpenApiTest()
    api.openApiData.value = 'hello'

    await api.sendOpenApiTest()

    expect(api.openApiResult.value).toBe('open_api is disabled')
    expect(api.openApiResultOk.value).toBe(false)
  })

  it('still reads a bare-string error body', async () => {
    authFetch.mockResolvedValue(new Response(JSON.stringify({ error: 'nope' }), { status: 400 }))
    const api = useOpenApiTest()
    api.openApiData.value = 'hello'

    await api.sendOpenApiTest()

    expect(api.openApiResult.value).toBe('nope')
  })
})
