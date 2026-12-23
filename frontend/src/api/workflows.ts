import { apiUrl, authFetch } from './client'
import { describeHttpError } from '../utils/httpError'

/** List workflow run summaries for the history view (newest first). */
export async function listWorkflowRuns(): Promise<any[]> {
  const res = await authFetch(apiUrl('/api/workflows/runs'))
  if (!res.ok) {
    throw new Error(await describeHttpError(res, 'Unable to list workflow runs'))
  }
  const body = await res.json()
  return Array.isArray(body?.runs) ? body.runs : []
}

/** Fetch a workflow run manifest (manager, workers, sequence). */
export async function getWorkflowRun(runId: string): Promise<any> {
  const res = await authFetch(apiUrl(`/api/workflows/runs/${encodeURIComponent(runId)}`))
  if (!res.ok) {
    throw new Error(await describeHttpError(res, 'Unable to load workflow run'))
  }
  return res.json()
}

/** Delete a historical workflow run (not currently bound to a sequence pane). */
export async function deleteWorkflowRun(runId: string): Promise<void> {
  const res = await authFetch(apiUrl(`/api/workflows/runs/${encodeURIComponent(runId)}`), {
    method: 'DELETE',
  })
  if (!res.ok) {
    throw new Error(await describeHttpError(res, 'Unable to delete workflow run'))
  }
}

/** Focus the tab holding `paneId` through the workflow run action. */
export async function focusWorkflowPane(runId: string, paneId: string): Promise<void> {
  const res = await authFetch(apiUrl(`/api/workflows/runs/${encodeURIComponent(runId)}/actions`), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ type: 'focus-pane', pane_id: paneId }),
  })
  if (!res.ok) {
    throw new Error(await describeHttpError(res, 'Unable to focus workflow pane'))
  }
}

/** Re-open a closed agent tab for `paneId` (or focus it when still open). */
export async function reopenWorkflowPane(runId: string, paneId: string): Promise<void> {
  const res = await authFetch(apiUrl(`/api/workflows/runs/${encodeURIComponent(runId)}/actions`), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ type: 'reopen-pane', pane_id: paneId }),
  })
  if (!res.ok) {
    throw new Error(await describeHttpError(res, 'Unable to reopen workflow pane'))
  }
}
