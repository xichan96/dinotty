// Directory upload (drag-and-drop / picker) for the file workspace preview.
export interface FileWorkspaceUploadDeps {
  traverseEntry: (entry: FileSystemEntry, base: string) => Promise<{ file: File; path: string }[]>
  uploadFiles: (files: { file: File; path: string }[], dir: string) => Promise<void>
}

export function useFileWorkspaceUpload(deps: FileWorkspaceUploadDeps) {
  async function onUploadToDir(dir: string, ev: DragEvent) {
    const items = ev.dataTransfer?.items
    if (!items) return
    const allFiles: { file: File; path: string }[] = []
    const promises: Promise<void>[] = []
    for (let i = 0; i < items.length; i++) {
      const entry = items[i].webkitGetAsEntry?.()
      if (entry) {
        promises.push(
          deps.traverseEntry(entry, '').then((files) => {
            allFiles.push(...files)
          })
        )
      }
    }
    try {
      await Promise.all(promises)
    } catch {
      /* ignore entries that vanish mid-read */
    }
    if (!allFiles.length) return
    await deps.uploadFiles(allFiles, dir)
  }

  return { onUploadToDir }
}
