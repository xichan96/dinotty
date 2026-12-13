<template>
  <section v-if="visible" class="settings-section" data-testid="agent-skill-card">
    <h3>{{ t('agentSkill.title') }}</h3>
    <p class="settings-hint">{{ t('agentSkill.hint') }}</p>

    <div v-for="agent in rows" :key="agent.id" class="agent-skill-row">
      <label class="agent-skill-pick">
        <input
          type="checkbox"
          :checked="selected.has(agent.id)"
          :disabled="requesting"
          @change="toggle(agent.id)"
        />
        <span class="agent-skill-name">{{ agent.label }}</span>
      </label>
      <span class="agent-skill-state" :class="`is-${agent.state}`">
        {{ t(`agentSkill.state.${agent.state}`) }}
      </span>
      <code class="agent-skill-path">{{ agent.path }}</code>
    </div>

    <button
      class="icon-btn"
      data-testid="agent-skill-install"
      :disabled="requesting || selected.size === 0"
      @click="installSelected"
    >
      {{ requesting ? t('agentSkill.installing') : t('agentSkill.install') }}
    </button>

    <p v-for="failed in installErrors" :key="failed.id" class="settings-error">
      {{ failed.id }}: {{ failed.error }}
    </p>
    <p v-if="operationError" class="settings-error">{{ t('agentSkill.error') }}</p>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from '../../composables/settings/useI18n'
import { useAgentSkill } from '../../composables/ui/useAgentSkill'
import { uiConfirm } from '../../composables/ui/useConfirm'
import { onAppForegroundGain } from '../../composables/app/useAppForeground'

const { t } = useI18n()
const { status, requesting, operationError, lastReport, visible, refresh, install } =
  useAgentSkill()

const selected = ref<Set<string>>(new Set())

const rows = computed(() => {
  const agents = status.value?.agents ?? []
  return agents.filter(
    (agent) => agent.detected || agent.state !== 'missing' || agent.id === 'agents'
  )
})

watch(
  rows,
  (agents) => {
    const next = new Set<string>()
    for (const agent of agents) {
      if (agent.detected && agent.state !== 'current' && agent.state !== 'modified') {
        next.add(agent.id)
      }
    }
    selected.value = next
  },
  { immediate: true }
)

const installErrors = computed(
  () => lastReport.value?.results.filter((result) => result.error) ?? []
)

function toggle(id: string) {
  const next = new Set(selected.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selected.value = next
}

async function installSelected() {
  const ids = [...selected.value]
  if (ids.length === 0) return

  const modified = rows.value.filter(
    (agent) => ids.includes(agent.id) && agent.state === 'modified'
  )
  let force = false
  if (modified.length > 0) {
    const names = modified.map((agent) => agent.label).join(', ')
    force = await uiConfirm(t('agentSkill.confirmOverwrite', { agents: names }), { danger: true })
    if (!force) return
  }
  await install(ids, force)
}

onMounted(() => {
  void refresh()
})

// A terminal `dinotty skill install` should be visible when the user returns to
// the app without reopening Settings.
const stopFocusRefresh = onAppForegroundGain(() => void refresh())
onBeforeUnmount(stopFocusRefresh)
</script>

<style scoped>
.agent-skill-row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin-bottom: 4px;
}
.agent-skill-pick {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 150px;
  font-size: 12px;
}
.agent-skill-state {
  font-size: 11px;
  color: var(--fg-muted);
  white-space: nowrap;
}
.agent-skill-state.is-update,
.agent-skill-state.is-modified {
  color: var(--warning);
}
.agent-skill-path {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
  font-size: 11px;
  color: var(--fg-muted);
}
</style>
