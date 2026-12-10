// HTTP surface of the plugin host API: the routes a plugin context can call,
// plus the URLs for its websockets. Transport stays in `client.ts`; the
// protocol/state half of the host lives in `composables/usePluginLoader.ts`.
import { authFetch, apiUrl, wsUrl } from '../composables/shared/apiBase'
import { describeHttpError } from '../utils/httpError'
import type {
  PluginReadDirResponse,
  PluginReadFileResponse,
  ProcessInfo,
  ProcessStartResponse,
  StorageKeysResponse,
  StorageValueResponse,
} from '../types/generated'

/** URL of a file shipped inside the plugin package. */
export function pluginAssetUrl(pluginId: string, relativePath: string): string {
  const clean = relativePath.replace(/^\.\//, '')
  const segments = clean.split('/').map(encodeURIComponent)
  return apiUrl(`/api/plugins/${pluginId}/${segments.join('/')}`)
}

export function pluginManifestUrl(pluginId: string): string {
  return apiUrl(`/api/plugins/${pluginId}/plugin.json`)
}

export function pluginEntryUrl(pluginId: string, entry: string): string {
  return apiUrl(`/api/plugins/${pluginId}/${entry.replace('./', '')}`)
}

export async function pluginFetchAsset(
  pluginId: string,
  relativePath: string,
  init?: RequestInit
): Promise<Response> {
  return authFetch(pluginAssetUrl(pluginId, relativePath), init)
}

export async function pluginManifest(pluginId: string): Promise<unknown> {
  const res = await authFetch(pluginManifestUrl(pluginId))
  if (!res.ok) throw new Error(`Plugin ${pluginId}: manifest not found (${res.status})`)
  return res.json()
}

export async function pluginEntryText(pluginId: string, entry: string): Promise<string> {
  const res = await authFetch(pluginEntryUrl(pluginId, entry))
  if (!res.ok) throw new Error(`Plugin ${pluginId}: failed to fetch ${entry} (${res.status})`)
  return res.text()
}

export async function pluginExec<T = unknown>(
  pluginId: string,
  args: unknown,
  options?: unknown
): Promise<T> {
  const res = await authFetch(apiUrl(`/api/plugins/${pluginId}/exec`), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ args, ...(options as object) }),
  })
  if (!res.ok) throw new Error(await describeHttpError(res, 'Plugin command failed'))
  return res.json() as Promise<T>
}

/** URL of the spawn socket; callers prime `getApiBase()` before `wsUrl`. */
export function pluginSpawnUrl(pluginId: string, args: unknown, options?: unknown): string {
  const query = new URLSearchParams({ args: JSON.stringify(args) })
  if (options) query.set('options', JSON.stringify(options))
  return wsUrl(`/api/plugins/${pluginId}/spawn?${query.toString()}`)
}

export async function pluginProcessStart(
  pluginId: string,
  args: unknown,
  options?: unknown
): Promise<ProcessStartResponse> {
  const res = await authFetch(apiUrl(`/api/plugins/${pluginId}/process/start`), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ args, ...(options as object) }),
  })
  if (!res.ok) throw new Error(await describeHttpError(res, 'Unable to start plugin process'))
  return res.json()
}

export async function pluginProcessList(pluginId: string): Promise<ProcessInfo[]> {
  const res = await authFetch(apiUrl(`/api/plugins/${pluginId}/process`))
  return res.json()
}

export async function pluginProcessStop(pluginId: string, pid: number): Promise<void> {
  const res = await authFetch(apiUrl(`/api/plugins/${pluginId}/process/${pid}`), {
    method: 'DELETE',
  })
  if (!res.ok) throw new Error(await describeHttpError(res, 'Unable to stop plugin process'))
}

export async function pluginProcessStopAll(pluginId: string): Promise<void> {
  const res = await authFetch(apiUrl(`/api/plugins/${pluginId}/process`), {
    method: 'DELETE',
  })
  if (!res.ok) throw new Error(await describeHttpError(res, 'Unable to stop plugin processes'))
}

/** Stop every process of one scope (the host uses this for `ui` on unload). */
export async function pluginProcessStopScope(pluginId: string, scope: string): Promise<void> {
  const res = await authFetch(apiUrl(`/api/plugins/${pluginId}/process?scope=${scope}`), {
    method: 'DELETE',
  })
  if (!res.ok) {
    throw new Error(await describeHttpError(res, 'Unable to stop plugin UI processes'))
  }
}

export async function pluginStorageGet<T = unknown>(
  pluginId: string,
  key: string
): Promise<T | undefined> {
  const res = await authFetch(apiUrl(`/api/plugins/${pluginId}/storage/${encodeURIComponent(key)}`))
  if (res.status === 404) return undefined
  const body = (await res.json()) as StorageValueResponse
  return body.value as T
}

export async function pluginStorageSet(
  pluginId: string,
  key: string,
  value: unknown
): Promise<void> {
  await authFetch(apiUrl(`/api/plugins/${pluginId}/storage/${encodeURIComponent(key)}`), {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ value }),
  })
}

export async function pluginStorageDelete(pluginId: string, key: string): Promise<void> {
  await authFetch(apiUrl(`/api/plugins/${pluginId}/storage/${encodeURIComponent(key)}`), {
    method: 'DELETE',
  })
}

export async function pluginStorageList(pluginId: string): Promise<string[]> {
  const res = await authFetch(apiUrl(`/api/plugins/${pluginId}/storage`))
  const body = (await res.json()) as StorageKeysResponse
  return body.keys
}

export async function pluginWorkspaceReadDir(
  pluginId: string,
  path: string
): Promise<PluginReadDirResponse> {
  const res = await authFetch(
    apiUrl(`/api/plugins/${pluginId}/workspace/readDir?path=${encodeURIComponent(path)}`)
  )
  if (!res.ok) throw new Error(await describeHttpError(res, 'workspace.readDir failed'))
  return res.json()
}

export async function pluginWorkspaceReadFile(
  pluginId: string,
  path: string
): Promise<PluginReadFileResponse> {
  const res = await authFetch(
    apiUrl(`/api/plugins/${pluginId}/workspace/readFile?path=${encodeURIComponent(path)}`)
  )
  if (!res.ok) throw new Error(await describeHttpError(res, 'workspace.readFile failed'))
  return res.json()
}

export async function pluginWorkspaceWriteFile(
  pluginId: string,
  path: string,
  content: string
): Promise<void> {
  const res = await authFetch(apiUrl(`/api/plugins/${pluginId}/workspace/file`), {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ path, content }),
  })
  if (!res.ok) throw new Error(await describeHttpError(res, 'workspace.writeFile failed'))
}

export async function pluginWorkspaceStat(pluginId: string, path: string): Promise<unknown> {
  const res = await authFetch(
    apiUrl(`/api/plugins/${pluginId}/workspace/stat?path=${encodeURIComponent(path)}`)
  )
  if (!res.ok) throw new Error(await describeHttpError(res, 'workspace.stat failed'))
  return res.json()
}

/** URL of the workspace watch socket; callers prime `getApiBase()` first. */
export function pluginWorkspaceWatchUrl(pluginId: string, path: string): string {
  const query = new URLSearchParams({ path })
  return wsUrl(`/ws/plugins/${pluginId}/workspace/watch?${query.toString()}`)
}

export async function pluginWorkspaceMkdir(pluginId: string, path: string): Promise<void> {
  const res = await authFetch(apiUrl(`/api/plugins/${pluginId}/workspace/mkdir`), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ path }),
  })
  if (!res.ok) throw new Error(await describeHttpError(res, 'workspace.mkdir failed'))
}

export async function pluginWorkspaceDelete(pluginId: string, path: string): Promise<void> {
  const res = await authFetch(
    apiUrl(`/api/plugins/${pluginId}/workspace/delete?path=${encodeURIComponent(path)}`),
    { method: 'DELETE' }
  )
  if (!res.ok) throw new Error(await describeHttpError(res, 'workspace.delete failed'))
}

export async function pluginWorkspaceRename(
  pluginId: string,
  path: string,
  newName: string
): Promise<void> {
  const res = await authFetch(apiUrl(`/api/plugins/${pluginId}/workspace/rename`), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ path, new_name: newName }),
  })
  if (!res.ok) throw new Error(await describeHttpError(res, 'workspace.rename failed'))
}

export async function pluginWorkspaceMove(
  pluginId: string,
  src: string,
  dest: string
): Promise<void> {
  const res = await authFetch(apiUrl(`/api/plugins/${pluginId}/workspace/move`), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ src, dest }),
  })
  if (!res.ok) throw new Error(await describeHttpError(res, 'workspace.move failed'))
}

/** Base64 of the digest; callers decode it into bytes. */
export async function pluginCryptoHash(
  pluginId: string,
  algorithm: string,
  dataB64: string
): Promise<string> {
  const res = await authFetch(apiUrl(`/api/plugins/${pluginId}/crypto/hash`), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ algorithm, data: dataB64 }),
  })
  if (!res.ok) throw new Error(`crypto.hash(${algorithm}) failed: ${res.status}`)
  const { bytes } = await res.json()
  return bytes
}

/** Base64 of the MAC; callers decode it into bytes. */
export async function pluginCryptoHmac(
  pluginId: string,
  algorithm: string,
  keyB64: string,
  dataB64: string
): Promise<string> {
  const res = await authFetch(apiUrl(`/api/plugins/${pluginId}/crypto/hmac`), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ algorithm, key: keyB64, data: dataB64 }),
  })
  if (!res.ok) throw new Error(`crypto.hmac(${algorithm}) failed: ${res.status}`)
  const { bytes } = await res.json()
  return bytes
}
/** Installed plugins with their manifests and load state. */
export async function fetchInstalledPlugins(): Promise<unknown> {
  const res = await authFetch(apiUrl('/api/plugins'))
  if (!res.ok) throw new Error(`list plugins failed: ${res.status}`)
  return res.json()
}
