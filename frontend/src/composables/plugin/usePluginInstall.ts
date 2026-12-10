// Side-loading plugin mutations: install from a directory, update from an
// archive, uninstall. The host answers 428 with the permissions an install
// wants; these operations surface that list to the caller's confirmation UI
// (the component owns the modal and the i18n) and retry with `approve_native`.
import { authFetch, apiUrl } from '../shared/apiBase'
import { errorPermissions } from '../../utils/apiError'
import { describeHttpError, describeRequestError } from '../../utils/httpError'

export interface PluginManifestSummary {
  name: string
  version: string
}

export type PluginInstallOutcome =
  { ok: true; manifest: PluginManifestSummary } | { ok: false; error: string }

export type PluginUninstallOutcome = { ok: true } | { ok: false; error: string }

export interface PluginInstallOptions {
  /** Ask the user to approve native permissions; `false` aborts the retry. */
  confirmNative: (permissions: string[]) => Promise<boolean>
}

async function requestedNativePermissions(res: Response): Promise<string[] | null> {
  if (res.status !== 428) return null
  return errorPermissions(await res.json().catch(() => null)) ?? []
}

async function readManifest(res: Response, fallback: string): Promise<PluginInstallOutcome> {
  if (!res.ok) return { ok: false, error: await describeHttpError(res, fallback) }
  return { ok: true, manifest: await res.json() }
}

export function usePluginInstall(options: PluginInstallOptions) {
  /**
   * POST a request that may demand native permissions; when the host answers
   * 428 the user is asked once and the request is repeated approved.
   */
  async function withNativeApproval(
    request: (approveNative: boolean) => Promise<Response>,
    fallback: string
  ): Promise<PluginInstallOutcome> {
    try {
      let res = await request(false)
      const permissions = await requestedNativePermissions(res)
      if (permissions && (await options.confirmNative(permissions))) {
        res = await request(true)
      }
      return await readManifest(res, fallback)
    } catch (error) {
      return { ok: false, error: describeRequestError(error, fallback) }
    }
  }

  function installFromDir(path: string, devLink: boolean): Promise<PluginInstallOutcome> {
    return withNativeApproval(
      (approveNative) =>
        authFetch(apiUrl('/api/plugins/install-dir'), {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            path,
            dev_link: devLink,
            approve_native: approveNative,
          }),
        }),
      'Install failed'
    )
  }

  function updateFromFile(id: string, file: File): Promise<PluginInstallOutcome> {
    return withNativeApproval((approveNative) => {
      const form = new FormData()
      form.append('file', file)
      return authFetch(
        apiUrl(`/api/plugins/${id}/update?approve_native=${approveNative ? 'true' : 'false'}`),
        { method: 'POST', body: form }
      )
    }, 'Update failed')
  }

  async function uninstall(id: string): Promise<PluginUninstallOutcome> {
    try {
      const res = await authFetch(apiUrl(`/api/plugins/${id}`), { method: 'DELETE' })
      if (!res.ok) return { ok: false, error: await describeHttpError(res, 'Uninstall failed') }
      return { ok: true }
    } catch (error) {
      return { ok: false, error: describeRequestError(error, 'Uninstall failed') }
    }
  }

  return { installFromDir, updateFromFile, uninstall }
}
