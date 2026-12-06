/**
 * The open-file function for one files pane. Registered by
 * `FileWorkspacePreview` and used by the Monaco editor opener.
 */
export interface WorkspaceNavigator {
  paneId: string
  openFile: (rel: string, line: number, column: number) => Promise<void> | void
}

const navigators = new Map<string, WorkspaceNavigator>()

export function registerWorkspaceNavigator(navigator: WorkspaceNavigator): void {
  navigators.set(navigator.paneId, navigator)
}

export function unregisterWorkspaceNavigator(paneId: string): void {
  navigators.delete(paneId)
}

export function getWorkspaceNavigator(paneId: string): WorkspaceNavigator | null {
  return navigators.get(paneId) ?? null
}
