<template>
  <div class="plugin-center">
    <header class="plugin-center-head">
      <h2>{{ t('settings.plugins.market') }}</h2>
      <p>{{ t('settings.plugins.marketDesc') }}</p>
    </header>
    <div class="plugin-center-body">
      <PluginsTab @open-plugin="openPlugin" />
    </div>
  </div>
</template>

<script setup lang="ts">
// Host view for the reserved `plugin-market` page. It reuses the settings
// plugin tab verbatim; the only difference is that opening an installed plugin
// has to go through the app-level launcher instead of bubbling to SettingsPanel.
import PluginsTab from '../settings/PluginsTab.vue'
import { useI18n } from '../../composables/settings/useI18n'

const { t } = useI18n()

function openPlugin(pluginId: string) {
  window.__dinotty_open_plugin?.(pluginId)
}
</script>

<style scoped>
.plugin-center {
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  padding: 18px 24px 22px;
  background: var(--bg);
  color: var(--fg);
}
.plugin-center-head,
.plugin-center-body {
  width: 100%;
  max-width: 1120px;
  margin: 0 auto;
}
.plugin-center-head {
  flex-shrink: 0;
  margin-bottom: 14px;
}
.plugin-center-head h2 {
  font-size: 18px;
  font-weight: 600;
  color: var(--fg-bright);
}
.plugin-center-head p {
  margin-top: 4px;
  font-size: 12px;
  color: var(--fg-muted);
}
.plugin-center-body {
  flex: 1;
  min-height: 0;
}
@media (max-width: 760px) {
  .plugin-center {
    padding: 14px;
  }
}
</style>
