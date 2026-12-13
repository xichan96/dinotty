import { computed, ref } from 'vue'
import { tauriInvoke } from '../app/useTransport'
import { isDesktopTauri } from './useAutostart'

export type AgentSkillState = 'missing' | 'current' | 'update' | 'modified'

export interface AgentSkillStatus {
  id: string
  label: string
  path: string
  detected: boolean
  state: AgentSkillState
  files: number
}

export interface AgentSkillStatusReport {
  packageVersion: string
  agents: AgentSkillStatus[]
}

export interface AgentSkillInstallResult {
  id: string
  path: string
  state: AgentSkillState
  error?: string
}

export interface AgentSkillInstallReport {
  results: AgentSkillInstallResult[]
}

/**
 * Status and install action for the bundled Agent Skills package.
 *
 * The desktop bridge delegates to `dinotty skill`, so this is the same code
 * path terminal users get. Nothing here assumes a particular agent.
 */
export function useAgentSkill() {
  const status = ref<AgentSkillStatusReport | null>(null)
  const loading = ref(false)
  const requesting = ref(false)
  const operationError = ref<string | null>(null)
  const lastReport = ref<AgentSkillInstallReport | null>(null)

  const visible = computed(() => isDesktopTauri() && !!status.value)

  async function refresh(): Promise<void> {
    if (!isDesktopTauri() || requesting.value) return
    loading.value = true
    try {
      status.value = (await tauriInvoke('agent_skill_status')) as AgentSkillStatusReport
    } catch {
      // Browser/mobile clients and older desktop builds have no bridge.
      status.value = null
    } finally {
      loading.value = false
    }
  }

  async function install(
    agents: string[],
    force: boolean
  ): Promise<AgentSkillInstallReport | null> {
    if (requesting.value || !status.value) return null
    requesting.value = true
    operationError.value = null
    let report: AgentSkillInstallReport | null = null
    try {
      report = (await tauriInvoke('install_agent_skill', {
        agents,
        force,
      })) as AgentSkillInstallReport
      lastReport.value = report
    } catch {
      operationError.value = 'installFailed'
      lastReport.value = null
    } finally {
      requesting.value = false
    }
    if (report) await refresh()
    return report
  }

  return { status, loading, requesting, operationError, lastReport, visible, refresh, install }
}
