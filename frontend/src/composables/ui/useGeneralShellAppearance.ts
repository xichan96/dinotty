// General settings: workspace badge mode, preview open mode and shell path.
import { computed, ref } from 'vue'
import type { Ref } from 'vue'
import type { PreviewOpenMode } from '../../types/floatWindow'
import type { WorkspaceBadgeMode } from '../settings/useSettings'
import { resolveWorkspaceBadgeMode } from '../workspace/useWorkspaceBadgeMode'
import { isTauri } from '../app/useTransport'

type PreviewPaneKind = 'files' | 'web'

export interface GeneralShellDeps {
  settings: {
    workspace_badge_mode?: WorkspaceBadgeMode | null
    preview_open_modes?: Record<string, PreviewOpenMode> | null
    shell?: string
    wsl_distro?: string | null
    shell_path?: string | null
  }
  saveSettings: () => unknown
  isMobile: Ref<boolean>
  t: (key: string) => string
}

export function useGeneralShellAppearance(deps: GeneralShellDeps) {
  const { settings, isMobile } = deps

  const wsBadgeEffective = computed(() =>
    resolveWorkspaceBadgeMode(settings.workspace_badge_mode ?? undefined, isMobile.value)
  )
  const wsBadgeModeOptions = computed(() => [
    { value: 'off', label: deps.t('settings.workspaceBadge.mode.off') },
    { value: 'tab', label: deps.t('settings.workspaceBadge.mode.tab') },
    { value: 'icon', label: deps.t('settings.workspaceBadge.mode.icon') },
    { value: 'both', label: deps.t('settings.workspaceBadge.mode.both') },
  ])

  function onWsBadgeModeChange(value: string) {
    settings.workspace_badge_mode = value as WorkspaceBadgeMode
    deps.saveSettings()
  }

  // 'window' is desktop-only; web/touch shows the float it falls back to.
  const desktopShell = isTauri()
  function previewOpenModeValue(kind: PreviewPaneKind): string {
    const mode = settings.preview_open_modes?.[kind] ?? 'split'
    return mode === 'window' && !desktopShell ? 'floating' : mode
  }
  function onPreviewOpenModeChange(kind: PreviewPaneKind, mode: string) {
    settings.preview_open_modes = {
      ...settings.preview_open_modes,
      [kind]: mode as PreviewOpenMode,
    }
    deps.saveSettings()
  }

  const shellPathInput = ref(settings.shell_path ?? '')

  function onShellSelection(selection: { kind: string; distro: string | null }) {
    settings.shell = selection.kind
    settings.wsl_distro = selection.kind === 'wsl' ? selection.distro : null
    if (selection.kind !== 'custom') {
      settings.shell_path = null
      shellPathInput.value = ''
    }
    deps.saveSettings()
  }

  function commitShellPath() {
    const trimmed = shellPathInput.value.trim()
    settings.shell_path = trimmed.length > 0 ? trimmed : null
    deps.saveSettings()
  }

  return {
    desktopShell,
    wsBadgeEffective,
    wsBadgeModeOptions,
    onWsBadgeModeChange,
    previewOpenModeValue,
    onPreviewOpenModeChange,
    shellPathInput,
    onShellSelection,
    commitShellPath,
  }
}
