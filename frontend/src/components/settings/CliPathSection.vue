<template>
  <section v-if="visible" class="settings-section" data-testid="cli-path-card">
    <h3>{{ t('cliPath.title') }}</h3>
    <div class="settings-row">
      <label>{{ pathLabel }}</label>
      <code class="cli-path-value">{{ displayPath }}</code>
    </div>
    <p v-if="status?.onPath" class="settings-hint">{{ t('cliPath.onPath') }}</p>
    <p v-else class="settings-hint">{{ t('cliPath.notOnPath') }}</p>
    <button
      v-if="status?.canInstall"
      class="icon-btn"
      data-testid="cli-path-install"
      :disabled="requesting"
      @click="installCliPath"
    >
      {{
        requesting
          ? t('cliPath.installing')
          : status?.platform === 'linuxAppImage' && status?.installed
            ? t('cliPath.reinstall')
            : t('cliPath.install')
      }}
    </button>
    <p v-if="status?.canInstall && status?.requiresAdmin" class="settings-hint">
      {{ t('cliPath.requiresAdmin') }}
    </p>
    <p v-if="supportText" class="settings-hint">{{ supportText }}</p>
    <p v-if="errorText" class="settings-error">{{ errorText }}</p>
  </section>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted } from 'vue'
import { useI18n } from '../../composables/settings/useI18n'
import { useCliPath } from '../../composables/ui/useCliPath'
import { onAppForegroundGain } from '../../composables/app/useAppForeground'

const { t } = useI18n()
const { status, requesting, operationError, visible, refresh, install } = useCliPath()

const displayPath = computed(() => {
  const value = status.value
  return value?.commandPath ?? value?.installPath ?? value?.cliPath ?? ''
})

// Only claim a "command" when a shell would actually resolve one. Otherwise the
// row shows the planned install location, so nobody tries to run a path that
// does not exist yet.
const pathLabel = computed(() =>
  status.value?.commandPath ? t('cliPath.command') : t('cliPath.installLocation')
)

const supportText = computed(() => {
  const value = status.value
  // Support reasons explain why installation is blocked. Once a shell resolves
  // our command, there is nothing left to install, so the note would only
  // contradict the "available on PATH" hint.
  if (!value?.supportReason || value.onPath) return ''
  if (value.supportReason === 'pathDirectoryNotOnPath') {
    return t('cliPath.support.pathDirectoryNotOnPath', { path: value.installPath ?? '' })
  }
  return t(`cliPath.support.${value.supportReason}`)
})

const errorText = computed(() => {
  const error = operationError.value
  return error ? t(`cliPath.error.${error}`) : ''
})

async function installCliPath() {
  await install(t('cliPath.adminPrompt'))
}

onMounted(() => {
  void refresh()
})

const stopFocusRefresh = onAppForegroundGain(() => void refresh())
onBeforeUnmount(stopFocusRefresh)
</script>

<style scoped>
.cli-path-value {
  min-width: 0;
  overflow-wrap: anywhere;
  font-size: 12px;
  color: var(--fg-muted);
}
</style>
