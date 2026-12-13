// Derived display state for the file workspace preview: error text, cwd label,
// inline-create placeholders, tree drawer visibility and delete confirmation.
import { computed, type Ref } from 'vue'
import { PanelLeftClose, PanelLeftOpen } from 'lucide-vue-next'
import { workspaceErrorKind } from './useFileWorkspaceBoot'

export interface FileWorkspaceDisplayDeps {
  t: (key: string) => string
  previewErr: Ref<{ rel?: string } | null>
  cwdLabel: Ref<string>
  inlineCreate: Ref<{ kind: 'file' | 'dir' } | null>
  treeCollapsed: Ref<boolean>
  layout: { narrow: Ref<boolean>; drawerOpen: Ref<boolean>; toggleDrawer: () => void }
  contextMenu: Ref<{ rel: string; isDir: boolean } | null>
  deleteConfirm: Ref<{ isDir: boolean; discardNeeded: boolean } | null>
  selectedRel: Ref<string | null>
  isBookmarked: (path: string) => boolean
  absolutePath: (rel: string) => string
}

export function useFileWorkspaceDisplay(deps: FileWorkspaceDisplayDeps) {
  const previewErrText = computed(() => {
    switch (workspaceErrorKind(deps.previewErr.value)) {
      case 'forbidden':
        return deps.t('filePreview.errPermission')
      case 'notFound':
        return deps.t('filePreview.errNotFound')
      case 'network':
        return deps.t('filePreview.errNetwork')
      default:
        return deps.t('filePreview.errUnknown')
    }
  })

  const cwdShort = computed(() => {
    const s = deps.cwdLabel.value
    if (s.length <= 36) return s
    return '…' + s.slice(-34)
  })

  const inlineCreateForTree = computed(() => deps.inlineCreate.value ?? undefined)

  const inlineInputPlaceholder = computed(() => {
    if (!deps.inlineCreate.value) return ''
    return deps.inlineCreate.value.kind === 'dir'
      ? deps.t('filePreview.nameFolder')
      : deps.t('filePreview.nameFile')
  })

  const treeVisible = computed(() => !deps.treeCollapsed.value || deps.layout.narrow.value)

  const collapseIcon = computed(() => {
    const collapsed = deps.layout.narrow.value
      ? !deps.layout.drawerOpen.value
      : deps.treeCollapsed.value
    return collapsed ? PanelLeftOpen : PanelLeftClose
  })

  const collapseToggleTitle = computed(() => {
    const collapsed = deps.layout.narrow.value
      ? !deps.layout.drawerOpen.value
      : deps.treeCollapsed.value
    return collapsed ? deps.t('previewPanel.expandTree') : deps.t('previewPanel.collapseTree')
  })

  function toggleTreeVisibility() {
    if (deps.layout.narrow.value) deps.layout.toggleDrawer()
    else deps.treeCollapsed.value = !deps.treeCollapsed.value
  }

  const ctxIsBookmarked = computed(() => {
    const rel = deps.contextMenu.value?.rel || deps.selectedRel.value
    if (!rel) return false
    return deps.isBookmarked(deps.absolutePath(rel))
  })

  const deleteConfirmMessage = computed(() => {
    const info = deps.deleteConfirm.value
    if (!info) return ''
    const base = info.isDir
      ? deps.t('filePreview.confirmDeleteFolder')
      : deps.t('filePreview.confirmDeleteFile')
    return info.discardNeeded ? `${deps.t('filePreview.discardChanges')}\n\n${base}` : base
  })

  return {
    previewErrText,
    cwdShort,
    inlineCreateForTree,
    inlineInputPlaceholder,
    treeVisible,
    collapseIcon,
    collapseToggleTitle,
    toggleTreeVisibility,
    ctxIsBookmarked,
    deleteConfirmMessage,
  }
}
