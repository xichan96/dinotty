/**
 * Where the errors the frontend cannot handle go.
 *
 * They used to go to the console of the browser and nowhere else, which is
 * nowhere on a phone. Three sources are caught: an error that escapes a
 * component of Vue (through the error handler of the app), one that escapes
 * to `window`, and a promise that nobody settled. Each is still written to
 * the console, and each is sent to the hub that served the page, which writes
 * it into its own log next to what the server was doing at the same moment.
 *
 * The reports are batched and capped, so a page in a broken loop can flood
 * neither the log nor the network. Nothing in here may throw: a reporter that
 * fails is one more error to report.
 */
import type { ComponentPublicInstance } from 'vue'
import { authFetch, hubApiUrl } from '../composables/shared/apiBase'
import { useSessionStore } from '../stores/sessionStore'

/** What raised the error. */
export type ErrorSource = 'vue' | 'window' | 'promise'

/** An error the frontend could not handle, as it is reported. */
export interface FrontendError {
  source: ErrorSource
  message: string
  stack: string
  /** The component, or the file and its line. */
  where: string
  /** The pane that was active when it happened, if there was one. */
  pane: string
}

// Kept in step with what the route accepts: `post_client_log` in `src/settings/logging.rs`.
const MAX_PER_REQUEST = 10
const MAX_MESSAGE_CHARS = 512
const MAX_STACK_CHARS = 2048
const MAX_WHERE_CHARS = 200

const FLUSH_AFTER_MS = 5000
const HOUR_MS = 60 * 60 * 1000
/**
 * The reports one page sends in an hour. The rest are dropped without a
 * trace: a page that is this broken has been heard.
 */
const MAX_PER_HOUR = 60

const queue: FrontendError[] = []
let flushTimer: number | undefined
let sentThisHour = 0
let hourStartedAt = 0
/** Set once the hub shows that it has no use for reports. */
let noTaker = false
let installed = false

/** Reports an error the frontend could not handle. */
export function reportFrontendError(error: FrontendError): void {
  try {
    console.error(
      `[dinotty] ${error.source} error${error.where ? ` in ${error.where}` : ''}: ${error.message}`,
      error.stack,
    )
    if (noTaker || !roomLeftThisHour()) return
    queue.push({
      source: error.source,
      message: cut(error.message, MAX_MESSAGE_CHARS),
      stack: cut(error.stack, MAX_STACK_CHARS),
      where: cut(error.where, MAX_WHERE_CHARS),
      pane: cut(error.pane, MAX_WHERE_CHARS),
    })
    scheduleFlush()
  } catch {
    // A reporter that fails has nothing to report it to.
  }
}

/** The error handler of the app: a component that could not render, or a handler of an event that threw. */
export function reportVueError(
  error: unknown,
  instance: ComponentPublicInstance | null,
  info: string,
): void {
  reportFrontendError({
    source: 'vue',
    message: describe(error),
    stack: stackOf(error),
    where: `${componentName(instance)} (${info})`,
    pane: activePane(),
  })
}

/**
 * Catches what escapes to the window. Called once per page, before the app is
 * created. Returns what stops it again.
 */
export function installErrorReporting(): () => void {
  if (installed) return () => {}
  installed = true

  const onError = (event: ErrorEvent) => {
    // A resource that fails to load fires `error` too, without being an exception.
    if (typeof event.message !== 'string') return
    reportFrontendError({
      source: 'window',
      message: event.message,
      stack: stackOf(event.error),
      where: `${fileOf(event.filename)}:${event.lineno}:${event.colno}`,
      pane: activePane(),
    })
  }
  const onRejection = (event: PromiseRejectionEvent) => {
    reportFrontendError({
      source: 'promise',
      message: describe(event.reason),
      stack: stackOf(event.reason),
      where: 'a promise nobody settled',
      pane: activePane(),
    })
  }
  // What is still queued when the page goes away goes now, while it still can.
  const onPageHide = () => {
    void flushErrorReports()
  }

  window.addEventListener('error', onError)
  window.addEventListener('unhandledrejection', onRejection)
  window.addEventListener('pagehide', onPageHide)
  return () => {
    window.removeEventListener('error', onError)
    window.removeEventListener('unhandledrejection', onRejection)
    window.removeEventListener('pagehide', onPageHide)
    installed = false
  }
}

/** Sends what was queued, in one request. */
export async function flushErrorReports(): Promise<void> {
  if (flushTimer !== undefined) {
    window.clearTimeout(flushTimer)
    flushTimer = undefined
  }
  const batch = queue.splice(0, MAX_PER_REQUEST)
  if (batch.length === 0) return
  sentThisHour += batch.length
  try {
    const response = await authFetch(hubApiUrl('/api/log/client'), {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ errors: batch }),
      keepalive: true,
    })
    // A hub of a version that has no such route is not asked again.
    if (response.status === 404 || response.status === 405) noTaker = true
  } catch {
    // The hub is gone or refuses the report. Nothing here can do anything about it.
  }
  if (queue.length > 0) scheduleFlush()
}

function scheduleFlush(): void {
  if (flushTimer !== undefined) return
  flushTimer = window.setTimeout(() => {
    void flushErrorReports()
  }, FLUSH_AFTER_MS)
}

/** Whether another report fits in what the page may send this hour. */
function roomLeftThisHour(): boolean {
  const now = Date.now()
  if (now - hourStartedAt >= HOUR_MS) {
    hourStartedAt = now
    sentThisHour = 0
  }
  return sentThisHour + queue.length < MAX_PER_HOUR
}

function activePane(): string {
  try {
    return useSessionStore().activePaneId ?? ''
  } catch {
    // Before the stores exist, and anywhere outside one.
    return ''
  }
}

function componentName(instance: ComponentPublicInstance | null): string {
  const options = instance?.$options as { name?: string; __name?: string } | null
  return options?.name ?? options?.__name ?? 'an unnamed component'
}

function describe(reason: unknown): string {
  if (reason instanceof Error) return reason.message || reason.name
  if (typeof reason === 'string') return reason
  try {
    return JSON.stringify(reason) ?? String(reason)
  } catch {
    return String(reason)
  }
}

function stackOf(reason: unknown): string {
  return reason instanceof Error ? (reason.stack ?? '') : ''
}

function cut(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, max)}…` : text
}

function fileOf(url: string): string {
  try {
    return new URL(url, window.location.href).pathname
  } catch {
    return url
  }
}
