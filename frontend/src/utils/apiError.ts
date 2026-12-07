export class ApiError extends Error {
  readonly status: number
  readonly code?: string

  constructor(message: string, status: number, code?: string) {
    super(message)
    this.name = 'ApiError'
    this.status = status
    this.code = code
  }
}

function record(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null
}

/**
 * The human-readable detail of an error body, in either shape the server has
 * sent: `{"error": "text"}` or `{"error": {"code", "message"}}`.
 *
 * Callers that read the body themselves (rather than going through
 * `apiErrorFromResponse`) use this so a migrated handler does not turn the
 * message into `[object Object]`.
 */
export function errorDetail(body: unknown): string | undefined {
  const error = record(body)?.error
  if (typeof error === 'string') return error
  const message = record(error)?.message
  return typeof message === 'string' ? message : undefined
}

/**
 * The permissions a 428 answer asks the user to approve.
 *
 * The current server nests them under `error.details`; older servers (and the
 * ones a remote client may still be pointed at) send them at the top level.
 */
export function errorPermissions(body: unknown): string[] | null {
  const top = record(body)
  const permissions = record(record(top?.error)?.details)?.permissions ?? top?.permissions
  return Array.isArray(permissions) ? (permissions as string[]) : null
}

export async function apiErrorFromResponse(
  response: Response,
  fallback: string
): Promise<ApiError> {
  const body = record(await response.json().catch(() => null))
  const error = body?.error
  const errorRecord = record(error)
  const code = typeof errorRecord?.code === 'string' ? errorRecord.code : undefined
  let detail = ''
  if (typeof error === 'string') {
    detail = error
  } else if (typeof errorRecord?.message === 'string') {
    detail = errorRecord.message
  } else if (typeof body?.message === 'string') {
    detail = body.message
  }
  const status = `HTTP ${response.status}${response.statusText ? ` ${response.statusText}` : ''}`
  const message = detail ? `${fallback}: ${detail} (${status})` : `${fallback} (${status})`

  return new ApiError(message, response.status, code)
}

export function apiErrorCode(error: unknown): string | undefined {
  if (error instanceof ApiError) return error.code
  if (error !== null && typeof error === 'object' && 'code' in error) {
    const code = (error as { code?: unknown }).code
    return typeof code === 'string' ? code : undefined
  }
  return undefined
}
