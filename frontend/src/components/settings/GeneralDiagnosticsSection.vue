<template>
  <CollapsibleSection :title="t('settings.log')" level="group">
    <section class="settings-section">
      <div class="settings-row">
        <label>{{ t('settings.log.enabled') }}</label>
        <label class="toggle">
          <input v-model="settings.log.enabled" type="checkbox" @change="saveSettings()" />
          <span class="toggle-track"><span class="toggle-thumb"></span></span>
        </label>
      </div>
      <p class="settings-hint">{{ t('settings.log.hint') }}</p>

      <template v-if="settings.log.enabled">
        <div class="settings-row mt-12">
          <label>{{ t('settings.log.path') }}</label>
          <input
            v-model="settings.log.path"
            class="shortcut-input"
            :placeholder="t('settings.log.pathHint')"
            @change="saveSettings()"
          />
        </div>
        <div class="settings-row mt-8">
          <label>{{ t('settings.log.maxSize') }}</label>
          <input
            v-model.number="settings.log.max_size_mb"
            type="number"
            class="shortcut-input"
            min="1"
            max="500"
            @change="saveSettings()"
          />
        </div>
        <div class="mt-12">
          <button class="icon-btn" @click="viewLog()">{{ t('settings.log.view') }}</button>
        </div>
      </template>
    </section>
  </CollapsibleSection>

  <CollapsibleSection :title="t('settings.diagnostics')" level="group">
    <section class="settings-section">
      <div class="settings-row">
        <label>{{ t('settings.diagnostics.panel') }}</label>
        <button class="icon-btn" type="button" @click="showDebugPanel()">
          {{ t('settings.diagnostics.show') }}
        </button>
      </div>
      <p class="settings-hint">{{ t('settings.diagnostics.hint') }}</p>
    </section>
  </CollapsibleSection>
</template>

<script setup lang="ts">
import CollapsibleSection from './CollapsibleSection.vue'

defineProps<{
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  settings: any
  saveSettings: () => unknown
  t: (key: string) => string
  viewLog: () => unknown
  showDebugPanel: () => unknown
}>()
</script>
