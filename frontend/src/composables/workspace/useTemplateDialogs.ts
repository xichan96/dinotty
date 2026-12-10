// Save/apply template dialog state and their toast handling.
import { computed, ref, type Ref } from 'vue'
import type { PaneLayout, Tab } from '../../types/pane'

export interface TemplateDialogsDeps {
  tabs: Ref<Tab[]>
  applyTemplate: (
    templateId: string,
    workspaceId?: string
  ) => Promise<{ warnings: string[] } | null | undefined>
  t: (key: string) => string
  toast?: { success: (message: string) => void; warning: (message: string) => void }
  showShellApiError: (error: unknown, fallbackKey: string) => void
}

export function useTemplateDialogs(deps: TemplateDialogsDeps) {
  const saveTemplateVisible = ref(false)
  const saveTemplateSourceTabId = ref('')
  const saveTemplateSourceLayout = computed<PaneLayout | null>(() => {
    const tab = deps.tabs.value.find((item) => item.paneId === saveTemplateSourceTabId.value)
    if (!tab || tab.type !== 'terminal') return null
    return tab.layout
  })

  function openSaveTemplateDialog(tabId: string) {
    const tab = deps.tabs.value.find((item) => item.paneId === tabId)
    if (!tab || tab.type !== 'terminal') return
    saveTemplateSourceTabId.value = tabId
    saveTemplateVisible.value = true
  }

  function onTemplateSaved(_templateId: string) {
    deps.toast?.success(deps.t('template.savedToast'))
  }

  const templatePickerVisible = ref(false)

  async function onTemplateApplied(
    templateId: string,
    scope: 'workspace' | 'global',
    workspaceId?: string
  ) {
    try {
      const result = await deps.applyTemplate(templateId, workspaceId)
      if (!result) return
      if (result.warnings.length > 0) {
        deps.toast?.warning(
          deps.t('template.applyWarningsToast').replace('{n}', String(result.warnings.length))
        )
      } else {
        deps.toast?.success(deps.t('template.applyToast'))
      }
    } catch (e: unknown) {
      deps.showShellApiError(e, 'template.applyFailed')
    }
    void scope
  }

  return {
    saveTemplateVisible,
    saveTemplateSourceTabId,
    saveTemplateSourceLayout,
    openSaveTemplateDialog,
    onTemplateSaved,
    templatePickerVisible,
    onTemplateApplied,
  }
}
