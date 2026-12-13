import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useAgentSkill, type AgentSkillStatusReport } from '../composables/ui/useAgentSkill'

const MISSING: AgentSkillStatusReport = {
  packageVersion: '0.32.8',
  agents: [
    {
      id: 'agents',
      label: 'Shared (.agents)',
      path: '/home/me/.agents/skills/dinotty',
      detected: true,
      state: 'missing',
      files: 11,
    },
  ],
}

const INSTALLED: AgentSkillStatusReport = {
  packageVersion: '0.32.8',
  agents: [{ ...MISSING.agents[0]!, state: 'current' }],
}

describe('useAgentSkill', () => {
  let invoke: ReturnType<typeof vi.fn>

  beforeEach(() => {
    invoke = vi.fn()
    ;(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = { invoke }
  })

  afterEach(() => {
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__
  })

  it('loads agent-neutral status from the bridge', async () => {
    invoke.mockResolvedValueOnce(MISSING)
    const skill = useAgentSkill()
    await skill.refresh()

    expect(invoke).toHaveBeenCalledWith('agent_skill_status', {})
    expect(skill.visible.value).toBe(true)
    expect(skill.status.value?.agents[0]?.detected).toBe(true)
  })

  it('passes selected agents and refreshes after install', async () => {
    invoke.mockResolvedValueOnce(MISSING)
    const skill = useAgentSkill()
    await skill.refresh()

    const report = {
      results: [{ id: 'agents', path: MISSING.agents[0]!.path, state: 'current' }],
    }
    invoke.mockResolvedValueOnce(report)
    invoke.mockResolvedValueOnce(INSTALLED)

    await expect(skill.install(['agents'], false)).resolves.toEqual(report)
    expect(invoke).toHaveBeenNthCalledWith(2, 'install_agent_skill', {
      agents: ['agents'],
      force: false,
    })
    expect(invoke).toHaveBeenNthCalledWith(3, 'agent_skill_status', {})
    expect(skill.status.value?.agents[0]?.state).toBe('current')
  })

  it('surfaces a bridge failure and clears the report', async () => {
    invoke.mockResolvedValueOnce(MISSING)
    const skill = useAgentSkill()
    await skill.refresh()

    invoke.mockRejectedValueOnce(new Error('sidecar missing'))
    await expect(skill.install(['agents'], true)).resolves.toBeNull()
    expect(skill.operationError.value).toBe('installFailed')
    expect(skill.lastReport.value).toBeNull()
  })
})
