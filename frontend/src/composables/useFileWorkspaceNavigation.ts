// Back/forward navigation inside the file workspace tree.
export interface FileWorkspaceNavDeps {
  canGoBack: () => boolean
  canGoForward: () => boolean
  goBack: () => { rel: string; isDir: boolean } | null
  goForward: () => { rel: string; isDir: boolean } | null
  ensureParentsExpanded: (rel: string) => Promise<void>
  scrollSelectedIntoView: () => Promise<void>
  selectDir: (rel: string) => void
  selectFile: (rel: string) => Promise<void>
}

export function useFileWorkspaceNavigation(deps: FileWorkspaceNavDeps) {
  async function doGoBack() {
    if (!deps.canGoBack()) return
    const entry = deps.goBack()
    if (!entry) return
    await deps.ensureParentsExpanded(entry.rel)
    if (entry.isDir) deps.selectDir(entry.rel)
    else await deps.selectFile(entry.rel)
    await deps.scrollSelectedIntoView()
  }

  async function doGoForward() {
    if (!deps.canGoForward()) return
    const entry = deps.goForward()
    if (!entry) return
    await deps.ensureParentsExpanded(entry.rel)
    if (entry.isDir) deps.selectDir(entry.rel)
    else await deps.selectFile(entry.rel)
    await deps.scrollSelectedIntoView()
  }

  return { doGoBack, doGoForward }
}
