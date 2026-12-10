<template>
  <div>
    <div class="plugin-tabs">
      <button class="plugin-tab" :class="{ active: tab === 'market' }" @click="selectTab('market')">
        {{ t('settings.plugins.market') }}
      </button>
      <button
        class="plugin-tab"
        :class="{ active: tab === 'installed' }"
        @click="selectTab('installed')"
      >
        {{ t('settings.plugins.installed') }} ({{ settingsPlugins.length }})
      </button>
    </div>

    <div v-if="statusMsg" :class="statusOk ? 'plugin-success-msg' : 'plugin-error-msg'">
      {{ statusMsg }}
    </div>

    <!-- Market Tab -->
    <div v-show="tab === 'market' && !detailPlugin">
      <div v-if="marketLoading" class="plugin-empty">
        {{ t('settings.plugins.loading') }}
      </div>
      <div v-else-if="marketError" class="plugin-error-msg">
        {{ t('settings.plugins.fetchError') }}: {{ marketError }}
        <button class="plugin-retry-btn" @click="fetchMarket()">
          {{ t('settings.plugins.retry') }}
        </button>
      </div>
      <template v-else>
        <div class="plugin-filter-bar">
          <input
            v-model="marketQuery"
            type="text"
            class="plugin-search-input"
            :placeholder="t('plugin.searchPlaceholder')"
          />
          <div class="plugin-category-chips">
            <button
              v-for="cat in categoryOptions"
              :key="cat.value || 'all'"
              class="plugin-category-chip"
              :class="{ active: marketCategory === cat.value }"
              @click="marketCategory = cat.value"
            >
              {{ cat.label }}
            </button>
          </div>
          <label class="plugin-toggle-inline">
            <input v-model="showIncompatibleModel" type="checkbox" />
            <span>{{ t('plugin.showIncompatible') }}</span>
          </label>
        </div>
        <div v-if="filteredMarketPlugins.length === 0" class="plugin-empty">
          {{ t('settings.plugins.noPlugins') }}
        </div>
        <div
          v-for="mp in filteredMarketPlugins"
          :key="mp.id"
          class="plugin-card plugin-card-clickable"
          :class="{ 'plugin-card-incompatible': !mp.compatible }"
          @click="openDetail(mp)"
        >
          <div class="plugin-card-header">
            <span class="plugin-card-name">{{ mp.name }}</span>
            <span v-if="mp.category" class="plugin-badge category">{{
              t('plugin.category.' + mp.category)
            }}</span>
            <span class="plugin-card-version">v{{ mp.version }}</span>
            <span v-if="mp.installed_version && !mp.has_update" class="plugin-badge installed">
              {{ t('settings.plugins.installedBadge') }}
            </span>
            <span v-if="mp.has_update" class="plugin-badge update">
              {{ t('settings.plugins.hasUpdate') }}
            </span>
            <span v-if="!mp.compatible" class="plugin-badge incompatible">
              {{ t('plugin.incompatible') }}
            </span>
          </div>
          <p class="plugin-card-desc">
            {{ localeIs(locale, 'zh') && mp.description_zh ? mp.description_zh : mp.description }}
          </p>
          <div class="plugin-card-actions">
            <button
              v-if="!mp.installed_version && mp.compatible"
              class="plugin-install-btn"
              :disabled="isBusy(mp.id)"
              @click.stop="onMarketInstall(mp)"
            >
              <span v-if="isBusy(mp.id)" class="plugin-spinner"></span>
              {{ t('settings.plugins.installFromMarket') }}
            </button>
            <button
              v-else-if="mp.has_update && mp.compatible"
              class="plugin-install-btn"
              :disabled="isBusy(mp.id)"
              @click.stop="onMarketInstall(mp)"
            >
              <span v-if="isBusy(mp.id)" class="plugin-spinner"></span>
              {{ t('settings.plugins.updateFromMarket') }}
            </button>
          </div>
        </div>
      </template>
    </div>

    <!-- Market Detail View -->
    <div v-if="tab === 'market' && detailPlugin" class="plugin-detail">
      <div class="plugin-detail-header">
        <button class="plugin-back-btn" @click="detailPlugin = null">
          <span class="plugin-back-arrow">&larr;</span> {{ t('settings.plugins.back') }}
        </button>
      </div>

      <div class="plugin-detail-info">
        <div class="plugin-detail-title-row">
          <span class="plugin-detail-name">{{ detailPlugin.name }}</span>
          <span class="plugin-card-version">v{{ detailPlugin.version }}</span>
          <span
            v-if="detailPlugin.installed_version && !detailPlugin.has_update"
            class="plugin-badge installed"
          >
            {{ t('settings.plugins.installedBadge') }}
          </span>
          <span v-if="detailPlugin.has_update" class="plugin-badge update">
            {{ t('settings.plugins.hasUpdate') }}
          </span>
        </div>
        <p v-if="detailPlugin.author" class="plugin-detail-author">
          {{ t('settings.plugins.author') }}: {{ detailPlugin.author }}
        </p>
        <p class="plugin-detail-desc">
          {{
            localeIs(locale, 'zh') && detailPlugin.description_zh
              ? detailPlugin.description_zh
              : detailPlugin.description
          }}
        </p>
        <div class="plugin-detail-actions">
          <button
            v-if="!detailPlugin.installed_version"
            class="plugin-install-btn"
            :disabled="isBusy(detailPlugin.id)"
            @click="onMarketInstall(detailPlugin)"
          >
            <span v-if="isBusy(detailPlugin.id)" class="plugin-spinner"></span>
            {{ t('settings.plugins.installFromMarket') }}
          </button>
          <button
            v-else-if="detailPlugin.has_update"
            class="plugin-install-btn"
            :disabled="isBusy(detailPlugin.id)"
            @click="onMarketInstall(detailPlugin)"
          >
            <span v-if="isBusy(detailPlugin.id)" class="plugin-spinner"></span>
            {{ t('settings.plugins.updateFromMarket') }}
          </button>
          <button
            v-if="detailPlugin.installed_version"
            class="plugin-action-btn plugin-danger"
            :disabled="isBusy(detailPlugin.id)"
            @click="onUninstall(detailPlugin.id)"
          >
            {{ t('settings.plugins.uninstall') }}
          </button>
          <a
            v-if="detailPlugin.homepage"
            :href="detailPlugin.homepage"
            target="_blank"
            class="plugin-link"
          >
            {{ t('settings.plugins.viewOnGithub') }}
          </a>
        </div>
      </div>

      <div class="plugin-detail-readme">
        <div v-if="readmeLoadingState" class="plugin-readme-loading">
          <span class="plugin-spinner"></span> {{ t('settings.plugins.loading') }}
        </div>
        <div
          v-else-if="readmeHtmlContent"
          class="plugin-readme-body"
          v-html="readmeHtmlContent"
        ></div>
        <div v-else class="plugin-readme-empty">{{ t('settings.plugins.noReadme') }}</div>
      </div>
    </div>

    <!-- Installed Tab -->
    <div v-show="tab === 'installed'">
      <div class="plugin-toolbar">
        <button
          class="plugin-action-btn"
          :disabled="isBusy('dir-install')"
          @click="showDirInstall = !showDirInstall"
        >
          <span v-if="isBusy('dir-install')" class="plugin-spinner"></span>
          {{ t('settings.plugins.installFolder') }}
        </button>
        <button class="plugin-action-btn" :disabled="isBusy('refresh')" @click="onRefresh">
          <span v-if="isBusy('refresh')" class="plugin-spinner"></span>
          {{ t('settings.plugins.refresh') }}
        </button>
      </div>
      <div v-if="showDirInstall" class="plugin-dir-install">
        <button class="plugin-browse-btn" @click="browseInstallDirectory">
          {{ installDirPath || t('settings.plugins.browseFolder') }}
        </button>
        <label class="plugin-dev-toggle" :title="t('settings.plugins.devLinkHint')">
          <input v-model="devLinkMode" type="checkbox" />
          <span>{{ t('settings.plugins.devLinkCheckbox') }}</span>
        </label>
        <button
          class="plugin-action-btn"
          :disabled="!installDirPath.trim() || isBusy('dir-install')"
          @click="onInstallFromDir"
        >
          <span v-if="isBusy('dir-install')" class="plugin-spinner"></span>
          {{ t('settings.plugins.install') }}
        </button>
      </div>

      <div v-if="settingsPlugins.length === 0" class="plugin-empty">
        {{ t('settings.plugins.none') }}
      </div>
      <template v-else>
        <div class="plugin-filter-bar">
          <input
            v-model="installedQuery"
            type="text"
            class="plugin-search-input"
            :placeholder="t('plugin.searchPlaceholder')"
          />
          <div class="plugin-category-chips">
            <button
              v-for="cat in categoryOptions"
              :key="cat.value || 'all'"
              class="plugin-category-chip"
              :class="{ active: installedCategory === cat.value }"
              @click="installedCategory = cat.value"
            >
              {{ cat.label }}
            </button>
          </div>
        </div>
        <div v-if="filteredSettingsPlugins.length === 0" class="plugin-empty">
          {{ t('settings.plugins.none') }}
        </div>
        <div v-for="p in filteredSettingsPlugins" :key="p.id" class="plugin-card">
          <div class="plugin-card-header">
            <span class="plugin-card-name">{{ p.name }}</span>
            <span v-if="p.category" class="plugin-badge category">{{
              t('plugin.category.' + p.category)
            }}</span>
            <span v-if="p.isDevLink" class="plugin-badge dev">{{
              t('settings.plugins.devBadge')
            }}</span>
            <span v-if="p.state === 'error'" class="plugin-badge error">error</span>
            <span class="plugin-card-version">v{{ p.version }}</span>
          </div>
          <p v-if="p.description" class="plugin-card-desc">{{ p.description }}</p>
          <p v-if="p.error" class="plugin-card-error">{{ p.error }}</p>
          <div v-if="p.permissions.length" class="plugin-permissions">
            <span class="plugin-permissions-label">{{ t('settings.plugins.permissions') }}</span>
            <code v-for="permission in p.permissions" :key="permission">{{ permission }}</code>
          </div>
          <div v-if="p.overlays.length" class="plugin-permissions">
            <span class="plugin-permissions-label">{{ t('settings.plugins.overlays') }}</span>
            <label v-for="oid in p.overlays" :key="oid" class="plugin-toggle-inline" :title="oid">
              <input
                type="checkbox"
                :checked="!hiddenOverlayIncludes(oid)"
                @change="onToggleOverlay(oid, ($event.target as HTMLInputElement).checked)"
              />
              <span>{{ overlayName(oid) }}</span>
            </label>
          </div>
          <div class="plugin-card-actions">
            <label
              v-if="!p.crowded"
              class="plugin-toggle-inline"
              :title="t('plugin.showInToolbar')"
            >
              <input
                type="checkbox"
                :checked="!hiddenToolbarIncludes(p.id)"
                @change="toggleToolbarVisible(p.id, ($event.target as HTMLInputElement).checked)"
              />
              <span>{{ t('plugin.showInToolbar') }}</span>
            </label>
            <button
              v-if="p.state === 'active' && p.hasComponent"
              class="plugin-install-btn"
              :disabled="isBusy(p.id)"
              @click="emit('open-plugin', p.id)"
            >
              {{ t('settings.plugins.openManagement') }}
            </button>
            <button
              v-if="p.crowded"
              class="plugin-action-btn plugin-settings-btn"
              :class="{ active: prefsOpen[p.id] }"
              :aria-expanded="!!prefsOpen[p.id]"
              @click="togglePrefs(p.id)"
            >
              {{ t('plugin.preferences') }}
            </button>
            <button
              v-if="p.marketEntry"
              class="plugin-install-btn"
              :disabled="isBusy(p.id)"
              @click="onUpdateFromRepo(p.marketEntry!)"
            >
              <span v-if="isBusy(p.id)" class="plugin-spinner"></span>
              {{ t('settings.plugins.updateFromMarket') }}
            </button>
            <label v-else class="plugin-action-btn" :class="{ disabled: isBusy(`update:${p.id}`) }">
              <input
                type="file"
                accept=".tar.gz,.tgz"
                hidden
                :disabled="isBusy(`update:${p.id}`)"
                @change="onUpdateFile($event, p.id)"
              />
              <span v-if="isBusy(`update:${p.id}`)" class="plugin-spinner"></span>
              <span>{{ t('settings.plugins.update') }}</span>
            </label>
            <button
              class="plugin-action-btn plugin-danger"
              :disabled="isBusy(p.id)"
              @click="onUninstall(p.id)"
            >
              {{ t('settings.plugins.uninstall') }}
            </button>
          </div>
          <div v-if="p.crowded && prefsOpen[p.id]" class="plugin-prefs-panel">
            <label class="plugin-toggle-inline" :title="t('plugin.showInToolbar')">
              <input
                type="checkbox"
                :checked="!hiddenToolbarIncludes(p.id)"
                @change="toggleToolbarVisible(p.id, ($event.target as HTMLInputElement).checked)"
              />
              <span>{{ t('plugin.showInToolbar') }}</span>
            </label>
            <label class="plugin-toggle-inline plugin-open-mode">
              <span>{{ t('plugin.openMode') }}</span>
              <select
                class="plugin-open-mode-select"
                :value="openModeOf(p.id)"
                @change="onOpenModeChange(p.id, ($event.target as HTMLSelectElement).value)"
              >
                <option value="tab">{{ t('plugin.openMode.tab') }}</option>
                <option value="floating">{{ t('plugin.openMode.floating') }}</option>
                <option value="pane">{{ t('plugin.openMode.pane') }}</option>
              </select>
            </label>
            <div v-if="openModeOf(p.id) === 'floating'" class="plugin-float-opacity-row">
              <span class="plugin-float-opacity-label">{{ t('plugin.floatOpacity') }}</span>
              <input
                type="range"
                min="0.3"
                max="1"
                step="0.05"
                class="plugin-float-opacity-range"
                :value="floatOpacityOf(p.id)"
                @input="onFloatOpacityInput(p.id, ($event.target as HTMLInputElement).value)"
                @change="onFloatOpacityCommit"
              />
              <span class="plugin-float-opacity-val">{{ floatOpacityPercent(p.id) }}%</span>
            </div>
          </div>
        </div>
      </template>
    </div>

    <FilePickerModal
      v-if="!isTauri()"
      :visible="showPicker"
      pane-id=""
      root="~"
      @update:visible="showPicker = $event"
      @select="onPickerSelect"
    />

    <ConfirmModal
      :visible="!!confirmUninstall"
      :title="t('settings.plugins.uninstall')"
      :message="t('settings.plugins.confirmUninstall')"
      :confirm-text="t('settings.plugins.uninstall')"
      :cancel-text="t('terminal.cancel')"
      @confirm="doUninstall"
      @cancel="confirmUninstall = null"
    />
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { localeIs, useI18n } from '../../composables/settings/useI18n'
import { describeRequestError } from '../../utils/httpError'
import { usePluginLoader } from '../../composables/plugin/usePluginLoader'
import { usePluginOverlaysStore } from '../../stores/pluginOverlays'
import { useMarketplace, type MarketPlugin } from '../../composables/plugin/useMarketplace'
import { hasHostPluginView } from '../../utils/hostPluginViews'
import { uiConfirm } from '../../composables/ui/useConfirm'
import { usePluginInstall } from '../../composables/plugin/usePluginInstall'
import { usePluginPrefs } from '../../composables/plugin/usePluginPrefs'
import { settings, saveSettings } from '../../composables/settings/useSettings'
import { isTauri, tauriInvoke } from '../../composables/app/useTransport'
import ConfirmModal from '../ui/ConfirmModal.vue'
import FilePickerModal from '../preview/FilePickerModal.vue'

const emit = defineEmits<{ 'open-plugin': [pluginId: string] }>()

const { t, locale } = useI18n()
const { loadedPlugins, loadAll, unloadPlugin } = usePluginLoader()
const overlayStore = usePluginOverlaysStore()
const {
  plugins: marketPlugins,
  loading: marketLoading,
  error: marketError,
  installing,
  fetchMarket,
  fetchReadme,
  installFromMarket,
} = useMarketplace()

const tab = ref<'market' | 'installed'>('market')
const statusMsg = ref('')
const statusOk = ref(false)
const devLinkMode = ref(false)
const showDirInstall = ref(false)
const installDirPath = ref('')
const busyOps = ref<Set<string>>(new Set())
const confirmUninstall = ref<string | null>(null)
const showPicker = ref(false)
const install = usePluginInstall({
  confirmNative: (permissions) => confirmNativePermissions(permissions),
})

// Per-card collapse state for the prefs (toolbar / open mode) behind the header gear.
const prefsOpen = ref<Record<string, boolean>>({})

function togglePrefs(pluginId: string) {
  prefsOpen.value = { ...prefsOpen.value, [pluginId]: !prefsOpen.value[pluginId] }
}

// Detail view state
const detailPlugin = ref<MarketPlugin | null>(null)
const readmeCache = ref<Map<string, string | null>>(new Map())
const readmeLoadingState = ref(false)

const readmeHtmlContent = computed(() => {
  if (!detailPlugin.value) return null
  const cached = readmeCache.value.get(detailPlugin.value.id)
  return cached ?? null
})

const settingsPlugins = computed(() =>
  Array.from(loadedPlugins.values())
    .map((p) => {
      const hasComponent = !!p.exports?.component || hasHostPluginView(p.id)
      return {
        id: p.id,
        name: p.manifest.name,
        version: p.manifest.version,
        description: p.manifest.description,
        state: p.state,
        error: p.error,
        hasComponent,
        // Component plugins keep the toolbar/open-mode prefs behind the header gear
        // (they also carry the open-mode select, which made the actions row crowded).
        crowded: p.state === 'active' && hasComponent,
        permissions: p.manifest.permissions ?? [],
        isDevLink: p.isDevLink,
        category: p.manifest.category,
        marketEntry: marketPlugins.value.find((mp) => mp.id === p.id),
        overlays: overlayStore.overlays
          .filter((o) => o.pluginId === p.id && !o.defaultHidden)
          .map((o) => o.id),
      }
    })
    .sort((a, b) => a.name.localeCompare(b.name))
)

const PLUGIN_CATEGORY_ORDER = ['system', 'dev', 'ai', 'files', 'network', 'other'] as const

const categoryOptions = computed(() => [
  { value: '', label: t('plugin.category.all') },
  ...PLUGIN_CATEGORY_ORDER.map((c) => ({ value: c, label: t(`plugin.category.${c}`) })),
])

const marketQuery = ref('')
const marketCategory = ref('')
const installedQuery = ref('')
const installedCategory = ref('')

const showIncompatibleModel = computed({
  get: () => settings.plugin_prefs?.show_incompatible ?? false,
  set: (v: boolean) => {
    settings.plugin_prefs = {
      ...(settings.plugin_prefs ?? {
        hidden_toolbar: [],
        hidden_overlays: [],
        show_incompatible: false,
      }),
      show_incompatible: v,
    }
    void saveSettings()
  },
})

function matchesQuery(query: string, fields: Array<string | undefined>): boolean {
  if (!query.trim()) return true
  const q = query.trim().toLowerCase()
  return fields.some((f) => f && f.toLowerCase().includes(q))
}

const filteredMarketPlugins = computed(() => {
  return marketPlugins.value
    .filter((mp) => (settings.plugin_prefs?.show_incompatible ? true : mp.compatible))
    .filter((mp) => !marketCategory.value || mp.category === marketCategory.value)
    .filter((mp) => matchesQuery(marketQuery.value, [mp.name, mp.id, mp.description, mp.author]))
    .sort((a, b) => a.name.localeCompare(b.name))
})

const filteredSettingsPlugins = computed(() => {
  return settingsPlugins.value
    .filter((p) => !installedCategory.value || p.category === installedCategory.value)
    .filter((p) => matchesQuery(installedQuery.value, [p.name, p.id, p.description]))
})

const {
  hiddenToolbarIncludes,
  toggleToolbarVisible,
  openModeOf,
  onOpenModeChange,
  floatOpacityOf,
  floatOpacityPercent,
  onFloatOpacityInput,
  onFloatOpacityCommit,
  hiddenOverlayIncludes,
  overlayName,
  onToggleOverlay,
} = usePluginPrefs()

function setStatus(msg: string, ok: boolean) {
  statusMsg.value = msg
  statusOk.value = ok
  setTimeout(() => {
    statusMsg.value = ''
  }, 4000)
}

function selectTab(value: 'market' | 'installed') {
  tab.value = value
  detailPlugin.value = null
}

function isBusy(key: string) {
  return installing.value.has(key) || busyOps.value.has(key)
}
function markBusy(key: string) {
  busyOps.value = new Set([...busyOps.value, key])
}
function unmarkBusy(key: string) {
  const next = new Set(busyOps.value)
  next.delete(key)
  busyOps.value = next
}

watch(
  tab,
  (val) => {
    if (
      val === 'market' &&
      marketPlugins.value.length === 0 &&
      !marketLoading.value &&
      !marketError.value
    ) {
      fetchMarket()
    }
  },
  { immediate: true }
)

async function renderMarkdown(src: string): Promise<string> {
  const [m, dp] = await Promise.all([import('marked'), import('dompurify')])
  const html = m.parse(src, { async: false }) as string
  return dp.default.sanitize(html)
}

async function openDetail(mp: MarketPlugin) {
  detailPlugin.value = mp
  if (readmeCache.value.has(mp.id)) return

  readmeLoadingState.value = true
  try {
    const md = await fetchReadme(mp.id)
    if (md) {
      const html = await renderMarkdown(md)
      readmeCache.value = new Map([...readmeCache.value, [mp.id, html]])
    } else {
      readmeCache.value = new Map([...readmeCache.value, [mp.id, null]])
    }
  } finally {
    readmeLoadingState.value = false
  }
}

async function onMarketInstall(mp: MarketPlugin) {
  let result = await installFromMarket(mp)
  if (result.permissions && (await confirmNativePermissions(result.permissions))) {
    result = await installFromMarket(mp, true)
  }
  if (result.ok) {
    setStatus(`Installed ${mp.name} v${mp.version}`, true)
    await loadAll()
    await fetchMarket()
    // Update detail plugin data only if already in detail view
    if (detailPlugin.value?.id === mp.id) {
      const updated = marketPlugins.value.find((p) => p.id === mp.id)
      if (updated) detailPlugin.value = updated
    }
  } else {
    setStatus(result.error || 'Install failed', false)
  }
}

async function onUpdateFromRepo(mp: MarketPlugin) {
  let result = await installFromMarket(mp)
  if (result.permissions && (await confirmNativePermissions(result.permissions))) {
    result = await installFromMarket(mp, true)
  }
  if (result.ok) {
    setStatus(`Updated ${mp.name} to v${mp.version}`, true)
    await unloadPlugin(mp.id)
    await loadAll()
    await fetchMarket()
  } else {
    setStatus(result.error || 'Update failed', false)
  }
}

function onPickerSelect(path: string) {
  installDirPath.value = path
  showPicker.value = false
}

async function browseInstallDirectory() {
  if (!isTauri()) {
    showPicker.value = true
    return
  }

  try {
    const selected = (await tauriInvoke('pick_workspace_dir', {
      base: installDirPath.value.trim() || undefined,
    })) as string | null
    if (selected) onPickerSelect(selected)
  } catch (error) {
    setStatus(describeRequestError(error, 'Unable to open folder picker'), false)
  }
}

function confirmNativePermissions(permissions: string[]): Promise<boolean> {
  return uiConfirm(
    `${t('settings.plugins.nativePermissionWarning')}\n\n${permissions.join('\n')}`,
    {
      title: t('settings.plugins.nativePermissionTitle'),
      confirmText: t('settings.plugins.nativePermissionApprove'),
      cancelText: t('terminal.cancel'),
    }
  )
}

async function onInstallFromDir() {
  const path = installDirPath.value.trim()
  if (!path) return
  markBusy('dir-install')
  try {
    const result = await install.installFromDir(path, devLinkMode.value)
    if (result.ok) {
      const mode = devLinkMode.value ? 'Linked' : 'Installed'
      setStatus(`${mode} ${result.manifest.name} v${result.manifest.version}`, true)
      installDirPath.value = ''
      showDirInstall.value = false
      await loadAll()
      await fetchMarket()
    } else {
      setStatus(result.error, false)
    }
  } finally {
    unmarkBusy('dir-install')
  }
}

async function onUpdateFile(e: Event, id: string) {
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  markBusy(`update:${id}`)
  try {
    const result = await install.updateFromFile(id, file)
    if (result.ok) {
      setStatus(`Updated ${result.manifest.name} to v${result.manifest.version}`, true)
      await unloadPlugin(id)
      await loadAll()
      await fetchMarket()
    } else {
      setStatus(result.error, false)
    }
  } finally {
    unmarkBusy(`update:${id}`)
    input.value = ''
  }
}

function onUninstall(id: string) {
  confirmUninstall.value = id
}

async function doUninstall() {
  const id = confirmUninstall.value!
  confirmUninstall.value = null
  const result = await install.uninstall(id)
  if (result.ok) {
    await unloadPlugin(id)
    setStatus(`Uninstalled ${id}`, true)
    await fetchMarket()
    if (detailPlugin.value?.id === id) {
      const updated = marketPlugins.value.find((p) => p.id === id)
      if (updated) detailPlugin.value = updated
    }
  } else {
    setStatus(result.error, false)
  }
}

async function onRefresh() {
  markBusy('refresh')
  try {
    await Promise.all([loadAll(), fetchMarket()])
    setStatus(t('settings.plugins.refresh') + ' ✓', true)
  } catch {
    setStatus('Refresh failed', false)
  } finally {
    unmarkBusy('refresh')
  }
}
</script>

<style scoped src="./PluginsTab.css"></style>
