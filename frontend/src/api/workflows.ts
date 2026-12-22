import { apiUrl, authFetch } from '../composables/shared/apiBase'
import { describeHttpError } from '../utils/httpError'

/** Fetch a workflow run manifest (manager, workers, sequence). */
export async function getWorkflowRun(runId: string): Promise<any> {
  const res = await authFetch(apiUrl(`/api/workflows/runs/${encodeURIComponent(runId)}`))
  if (!res.ok) {
    throw new Error(await describeHttpError(res, 'Unable to load workflow run'))
  }
  return res.json()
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
