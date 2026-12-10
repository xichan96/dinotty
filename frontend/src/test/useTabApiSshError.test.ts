import { beforeEach, describe, expect, it, vi } from 'vitest'

const authFetch = vi.fn()

vi.mock('../composables/shared/apiBase', () => ({
  apiUrl: (path: string) => path,
  authFetch: (...args: unknown[]) => authFetch(...args),
}))

import { apiCreateSshQuickTab, type SshConnectRequest } from '../composables/layout/useTabApi'

const request: SshConnectRequest = {
  host: 'example.internal',
  port: 22,
  username: 'deploy',
  auth: { type: 'password', password: 'x' },
}

describe('SSH connect errors', () => {
  beforeEach(() => authFetch.mockReset())

  it('surfaces the message from the shared error envelope', async () => {
    authFetch.mockResolvedValue(
      new Response(
        JSON.stringify({
          error: { code: 'ssh_tab_failed', message: 'could not reach the host' },
        }),
        { status: 502 }
      )
    )

    await expect(apiCreateSshQuickTab(request)).rejects.toThrow('could not reach the host')
  })

  it('falls back to the status when the body has no detail', async () => {
    authFetch.mockResolvedValue(new Response('{}', { status: 502 }))

    await expect(apiCreateSshQuickTab(request)).rejects.toThrow('SSH connect failed: 502')
  })
})
