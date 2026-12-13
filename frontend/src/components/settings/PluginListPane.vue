<template>
  <aside class="plugin-list-pane" data-tour="plugin-market-list">
    <div class="plugin-list-head">
      <input
        v-model="query"
        type="text"
        class="plugin-search-input"
        :placeholder="t('plugin.searchPlaceholder')"
      />
      <div class="plugin-list-filters">
        <select v-model="category" class="plugin-list-select">
          <option v-for="cat in categoryOptions" :key="cat.value || 'all'" :value="cat.value">
            {{ cat.label }}
          </option>
        </select>
        <label v-if="tab === 'market'" class="plugin-toggle-inline">
          <input v-model="showIncompatible" type="checkbox" />
          <span>{{ t('plugin.showIncompatible') }}</span>
        </label>
        <button
          v-else
          class="plugin-action-btn plugin-list-refresh"
          :disabled="isBusy('refresh')"
          @click="$emit('refresh')"
        >
          <span v-if="isBusy('refresh')" class="plugin-spinner"></span>
          {{ t('settings.plugins.refresh') }}
        </button>
      </div>
      <div v-if="tab === 'installed'" class="plugin-toolbar">
        <button
          class="plugin-action-btn"
          :disabled="isBusy('dir-install')"
          @click="showDirInstall = !showDirInstall"
        >
          <span v-if="isBusy('dir-install')" class="plugin-spinner"></span>
          {{ t('settings.plugins.installFolder') }}
        </button>
      </div>
      <div v-if="tab === 'installed' && showDirInstall" class="plugin-dir-install">
        <button class="plugin-browse-btn" @click="$emit('browse')">
          {{ installDirPath || t('settings.plugins.browseFolder') }}
        </button>
        <label class="plugin-dev-toggle" :title="t('settings.plugins.devLinkHint')">
          <input v-model="devLinkMode" type="checkbox" />
          <span>{{ t('settings.plugins.devLinkCheckbox') }}</span>
        </label>
        <button
          class="plugin-action-btn"
          :disabled="!installDirPath.trim() || isBusy('dir-install')"
          @click="$emit('install-from-dir')"
        >
          <span v-if="isBusy('dir-install')" class="plugin-spinner"></span>
          {{ t('settings.plugins.install') }}
        </button>
      </div>
    </div>

    <div class="plugin-list-scroll">
      <div v-if="tab === 'market' && marketLoading" class="plugin-empty">
        {{ t('settings.plugins.loading') }}
      </div>
      <div v-else-if="tab === 'market' && marketError" class="plugin-error-msg">
        {{ t('settings.plugins.fetchError') }}: {{ marketError }}
        <button class="plugin-retry-btn" @click="$emit('retry')">
          {{ t('settings.plugins.retry') }}
        </button>
      </div>
      <div v-else-if="items.length === 0" class="plugin-empty">
        {{ tab === 'market' ? t('settings.plugins.noPlugins') : t('settings.plugins.none') }}
      </div>
      <button
        v-for="item in items"
        :key="item.id"
        class="plugin-list-item"
        :class="{ active: selectedId === item.id, incompatible: !item.compatible }"
        :data-plugin-id="item.id"
        @click="$emit('select', item.id)"
      >
        <PluginIcon class="plugin-list-icon" :icon="item.icon" :name="item.name" :size="30" />
        <span class="plugin-list-main">
          <span class="plugin-list-name">{{ item.name }}</span>
          <span class="plugin-list-meta">
            <template v-if="item.author">{{ item.author }} · </template>v{{ item.version }}
            <template v-if="item.installedVersion && item.installedVersion !== item.version">
              · {{ t('plugin.installedVersion', { version: item.installedVersion }) }}
            </template>
          </span>
          <span v-if="item.description" class="plugin-list-desc">{{ item.description }}</span>
        </span>
        <span class="plugin-list-badges">
          <span v-if="!item.compatible" class="plugin-badge incompatible">
            {{ t('plugin.incompatible') }}
          </span>
          <span v-else-if="item.hasUpdate" class="plugin-badge update">
            {{ t('settings.plugins.hasUpdate') }}
          </span>
          <span v-else-if="item.installed" class="plugin-badge installed">
            {{ t('settings.plugins.installedBadge') }}
          </span>
          <span v-if="item.isDevLink" class="plugin-badge dev">
            {{ t('settings.plugins.devBadge') }}
          </span>
          <span v-if="item.error" class="plugin-badge error">error</span>
        </span>
      </button>
    </div>
  </aside>
</template>

<script setup lang="ts">
import PluginIcon from '../plugin/PluginIcon.vue'
import { useI18n } from '../../composables/settings/useI18n'
import type { PluginListItem } from '../../composables/plugin/pluginCatalogTypes'

defineProps<{
  tab: 'market' | 'installed'
  categoryOptions: Array<{ value: string; label: string }>
  isBusy: (key: string) => boolean
  marketLoading: boolean
  marketError: string
  items: PluginListItem[]
  selectedId: string | null
}>()

defineEmits<{
  refresh: []
  browse: []
  'install-from-dir': []
  retry: []
  select: [id: string]
}>()

const query = defineModel<string>('query', { required: true })
const category = defineModel<string>('category', { required: true })
const showIncompatible = defineModel<boolean>('showIncompatible', { required: true })
const showDirInstall = defineModel<boolean>('showDirInstall', { required: true })
const installDirPath = defineModel<string>('installDirPath', { required: true })
const devLinkMode = defineModel<boolean>('devLinkMode', { required: true })

const { t } = useI18n()
</script>

<style scoped src="./PluginListPane.css"></style>
