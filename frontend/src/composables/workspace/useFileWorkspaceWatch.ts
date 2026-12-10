// Tree watch socket wiring for the file workspace preview.
import { computed, type Ref } from 'vue'
import { useFileWatch } from './useFileWatch'
import type { DirEntry } from '../../components/workspace/TreeRows'

export interface FileWorkspaceWatchDeps {
  apiPaneId: Ref<string>
  isSsh: Ref<boolean>
  cwdLabel: Ref<string>
  expanded: Ref<Set<string>>
  childCache: Ref<Record<string, DirEntry[]>>
  fetchList: (rel: string) => Promise<DirEntry[]>
  fetchGitStatus: () => Promise<void>
  onWatchedFileChanged: (rel: string) => void
  onWatchedFileDeleted: (rel: string) => void
}

export function useFileWorkspaceWatch(deps: FileWorkspaceWatchDeps) {
  /** SSH panes have no local watcher behind them. */
  const canWatch = computed(() => !deps.isSsh.value)

  async function refreshAfterWatchReconnect() {
    const dirs = [...new Set(['', ...deps.expanded.value])]
    await Promise.all(
      dirs.map(async (dir) => {
        try {
          const entries = await deps.fetchList(dir)
          deps.childCache.value = { ...deps.childCache.value, [dir]: entries }
        } catch {
          /* ignore a directory that vanished */
        }
      })
    )
    await deps.fetchGitStatus()
  }

  const fileWatch = useFileWatch({
    paneId: () => deps.apiPaneId.value,
    cwdLabel: deps.cwdLabel,
    expanded: deps.expanded,
    childCache: deps.childCache,
    fetchList: deps.fetchList,
    canWatch: () => canWatch.value,
    onFileChanged: deps.onWatchedFileChanged,
    onFileDeleted: deps.onWatchedFileDeleted,
    onReconnected: () => void refreshAfterWatchReconnect(),
  })

  /** Boot connects through this, so SSH never even schedules a watcher. */
  function connectTreeWatchSocket() {
    if (!canWatch.value) return
    return fileWatch.connectTreeWatchSocket()
  }

  return {
    canWatch,
    connectTreeWatchSocket,
    disconnectTreeWatchSocket: fileWatch.disconnectTreeWatchSocket,
  }
}
