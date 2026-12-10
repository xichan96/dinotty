import { beforeEach, describe, expect, it, vi } from 'vitest'

const transportMocks = vi.hoisted(() => ({
  authFetch: vi.fn(),
}))

vi.mock('../composables/shared/apiBase', () => ({
  authFetch: transportMocks.authFetch,
  apiUrl: (path: string) => path,
}))

import { usePluginInstall } from '../composables/plugin/usePluginInstall'

function ok(body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { 'Content-Type': 'application/json' },
  })
}

function permissionsResponse(permissions: string[]): Response {
  return new Response(JSON.stringify({ error: { details: { permissions } } }), {
    status: 428,
    headers: { 'Content-Type': 'application/json' },
  })
}

describe('usePluginInstall', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('installs a directory once when no native permissions are requested', async () => {
    transportMocks.authFetch.mockResolvedValue(ok({ name: 'sample', version: '1.0.0' }))
    const confirmNative = vi.fn()
    const install = usePluginInstall({ confirmNative })

    const result = await install.installFromDir('/plugins/sample', false)

    expect(result).toEqual({ ok: true, manifest: { name: 'sample', version: '1.0.0' } })
    expect(confirmNative).not.toHaveBeenCalled()
    expect(transportMocks.authFetch).toHaveBeenCalledTimes(1)
    const [url, init] = transportMocks.authFetch.mock.calls[0]
    expect(url).toBe('/api/plugins/install-dir')
    expect(JSON.parse(init.body)).toMatchObject({
      path: '/plugins/sample',
      dev_link: false,
      approve_native: false,
    })
  })

  it('asks once on 428 and retries with native approval', async () => {
    transportMocks.authFetch
      .mockResolvedValueOnce(permissionsResponse(['shell', 'fs']))
      .mockResolvedValueOnce(ok({ name: 'native', version: '2.0.0' }))
    const confirmNative = vi.fn().mockResolvedValue(true)
    const install = usePluginInstall({ confirmNative })

    const result = await install.installFromDir('/plugins/native', true)

    expect(confirmNative).toHaveBeenCalledWith(['shell', 'fs'])
    expect(transportMocks.authFetch).toHaveBeenCalledTimes(2)
    const second = JSON.parse(transportMocks.authFetch.mock.calls[1][1].body)
    expect(second).toMatchObject({ approve_native: true, dev_link: true })
    expect(result).toEqual({ ok: true, manifest: { name: 'native', version: '2.0.0' } })
  })

  it('does not retry when the user declines native permissions', async () => {
    transportMocks.authFetch.mockResolvedValue(permissionsResponse(['shell']))
    const confirmNative = vi.fn().mockResolvedValue(false)
    const install = usePluginInstall({ confirmNative })

    const result = await install.installFromDir('/plugins/native', false)

    expect(transportMocks.authFetch).toHaveBeenCalledTimes(1)
    expect(result.ok).toBe(false)
  })

  it('reports the HTTP failure text when an install is refused', async () => {
    transportMocks.authFetch.mockResolvedValue(
      new Response(JSON.stringify({ error: { code: 'invalid', message: 'bad manifest' } }), {
        status: 400,
        statusText: 'Bad Request',
      })
    )
    const install = usePluginInstall({ confirmNative: vi.fn() })

    const result = await install.installFromDir('/plugins/broken', false)

    expect(result).toEqual({
      ok: false,
      error: 'Install failed: bad manifest (HTTP 400 Bad Request)',
    })
  })

  it('updates from an archive with a FormData and the approval flag in the query', async () => {
    transportMocks.authFetch.mockResolvedValue(ok({ name: 'sample', version: '3.0.0' }))
    const install = usePluginInstall({ confirmNative: vi.fn() })
    const file = new File(['zip'], 'sample.zip')

    const result = await install.updateFromFile('sample', file)

    expect(result).toEqual({ ok: true, manifest: { name: 'sample', version: '3.0.0' } })
    const [url, init] = transportMocks.authFetch.mock.calls[0]
    expect(url).toBe('/api/plugins/sample/update?approve_native=false')
    expect(init.method).toBe('POST')
    expect(init.body).toBeInstanceOf(FormData)
  })

  it('uninstalls with DELETE and reports failures', async () => {
    transportMocks.authFetch.mockResolvedValueOnce(new Response(null, { status: 200 }))
    const install = usePluginInstall({ confirmNative: vi.fn() })

    await expect(install.uninstall('sample')).resolves.toEqual({ ok: true })

    transportMocks.authFetch.mockResolvedValueOnce(
      new Response(JSON.stringify({ error: { message: 'not installed' } }), { status: 404 })
    )
    const refused = await install.uninstall('sample')
    expect(refused.ok).toBe(false)
    if (!refused.ok) expect(refused.error).toContain('Uninstall failed')
  })

  it('turns a transport failure into a readable message', async () => {
    transportMocks.authFetch.mockRejectedValue(new TypeError('Failed to fetch'))
    const install = usePluginInstall({ confirmNative: vi.fn() })

    await expect(install.uninstall('sample')).resolves.toEqual({
      ok: false,
      error: 'Uninstall failed: Failed to fetch',
    })
  })
})
