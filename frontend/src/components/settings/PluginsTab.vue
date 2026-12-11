<template>
  <div class="plugin-center-layout">
    <div v-if="statusMsg" :class="statusOk ? 'plugin-success-msg' : 'plugin-error-msg'">
      {{ statusMsg }}
    </div>

    <div class="plugin-tabs">
      <button class="plugin-tab" :class="{ active: tab === 'market' }" @click="selectTab('market')">
        {{ t('plugin.market.tab') }}
      </button>
      <button
        class="plugin-tab"
        :class="{ active: tab === 'installed' }"
        @click="selectTab('installed')"
      >
        {{ t('settings.plugins.installed') }} ({{ settingsPlugins.length }})
      </button>
    </div>

    <div class="plugin-split" :class="{ 'has-selection': !!selectedPlugin }">
      <!-- ── Left: plugin list ───────────────────────────────────────── -->
      <aside class="plugin-list-pane" data-tour="plugin-market-list">
        <div class="plugin-list-head">
          <input
            v-model="listQuery"
            type="text"
            class="plugin-search-input"
            :placeholder="t('plugin.searchPlaceholder')"
          />
          <div class="plugin-list-filters">
            <select v-model="listCategory" class="plugin-list-select">
              <option v-for="cat in categoryOptions" :key="cat.value || 'all'" :value="cat.value">
                {{ cat.label }}
              </option>
            </select>
            <label v-if="tab === 'market'" class="plugin-toggle-inline">
              <input v-model="showIncompatibleModel" type="checkbox" />
              <span>{{ t('plugin.showIncompatible') }}</span>
            </label>
            <button
              v-else
              class="plugin-action-btn plugin-list-refresh"
              :disabled="isBusy('refresh')"
              @click="onRefresh"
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
        </div>

        <div class="plugin-list-scroll">
          <div v-if="tab === 'market' && marketLoading" class="plugin-empty">
            {{ t('settings.plugins.loading') }}
          </div>
          <div v-else-if="tab === 'market' && marketError" class="plugin-error-msg">
            {{ t('settings.plugins.fetchError') }}: {{ marketError }}
            <button class="plugin-retry-btn" @click="fetchMarket()">
              {{ t('settings.plugins.retry') }}
            </button>
          </div>
          <div v-else-if="activeListItems.length === 0" class="plugin-empty">
            {{ tab === 'market' ? t('settings.plugins.noPlugins') : t('settings.plugins.none') }}
          </div>
          <button
            v-for="item in activeListItems"
            :key="item.id"
            class="plugin-list-item"
            :class="{ active: selectedId === item.id, incompatible: !item.compatible }"
            :data-plugin-id="item.id"
            @click="selectPlugin(item.id)"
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

      <!-- ── Right: detail ──────────────────────────────────────────── -->
      <section class="plugin-detail-pane">
        <div v-if="!selectedPlugin" class="plugin-detail-empty">
          <div class="plugin-detail-empty-icon">
            <svg
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.6"
              stroke-linecap="round"
              stroke-linejoin="round"
            >
              <rect x="3" y="3" width="7" height="7" rx="1" />
              <rect x="14" y="3" width="7" height="7" rx="1" />
              <rect x="3" y="14" width="7" height="7" rx="1" />
              <rect x="14" y="14" width="7" height="7" rx="1" />
            </svg>
          </div>
          <p>{{ t('plugin.selectPrompt') }}</p>
        </div>

        <div v-else class="plugin-detail-content">
          <button class="plugin-detail-back" @click="selectedId = null">
            <span>&larr;</span> {{ t('settings.plugins.back') }}
          </button>

          <div class="plugin-detail-head">
            <PluginIcon
              class="plugin-detail-icon"
              :icon="selectedPlugin.icon"
              :name="selectedPlugin.name"
              :size="48"
            />
            <div class="plugin-detail-title">
              <div class="plugin-detail-name">
                {{ selectedPlugin.name }}
                <span class="plugin-detail-version">v{{ selectedPlugin.version }}</span>
              </div>
              <div class="plugin-detail-meta">
                <template v-if="selectedPlugin.author"
                  >{{ t('settings.plugins.author') }}: {{ selectedPlugin.author }} ·
                </template>
                <template v-if="selectedPlugin.category">
                  {{ t(`plugin.category.${selectedPlugin.category}`) }}
                </template>
              </div>
              <div class="plugin-detail-badges">
                <span v-if="selectedPlugin.installed" class="plugin-badge installed">
                  {{ t('settings.plugins.installedBadge') }}
                </span>
                <span v-if="selectedPlugin.hasUpdate" class="plugin-badge update">
                  {{ t('settings.plugins.hasUpdate') }}
                </span>
                <span v-if="!selectedPlugin.compatible" class="plugin-badge incompatible">
                  {{ t('plugin.incompatible') }}
                </span>
                <span v-if="selectedPlugin.isDevLink" class="plugin-badge dev">
                  {{ t('settings.plugins.devBadge') }}
                </span>
                <span v-if="selectedPlugin.state === 'error'" class="plugin-badge error">
                  error
                </span>
              </div>
            </div>
          </div>

          <div class="plugin-detail-actions">
            <button
              v-if="!selectedPlugin.installed && selectedPlugin.marketEntry"
              class="plugin-install-btn"
              :disabled="!selectedPlugin.compatible || isBusy(selectedPlugin.id)"
              @click="onSelectedMarketInstall"
            >
              <span v-if="isBusy(selectedPlugin.id)" class="plugin-spinner"></span>
              {{ t('settings.plugins.installFromMarket') }}
            </button>
            <button
              v-else-if="selectedPlugin.hasUpdate && selectedPlugin.marketEntry"
              class="plugin-install-btn"
              :disabled="isBusy(selectedPlugin.id)"
              @click="onSelectedMarketInstall"
            >
              <span v-if="isBusy(selectedPlugin.id)" class="plugin-spinner"></span>
              {{ t('settings.plugins.updateFromMarket') }}
            </button>
            <button
              v-if="
                selectedPlugin.installed &&
                selectedPlugin.state === 'active' &&
                selectedPlugin.hasComponent
              "
              class="plugin-install-btn"
              @click="emit('open-plugin', selectedPlugin.id)"
            >
              {{ t('settings.plugins.openManagement') }}
            </button>
            <label
              v-if="selectedPlugin.installed && !selectedPlugin.marketEntry"
              class="plugin-action-btn"
              :class="{ disabled: isBusy(`update:${selectedPlugin.id}`) }"
            >
              <input
                type="file"
                accept=".tar.gz,.tgz"
                hidden
                :disabled="isBusy(`update:${selectedPlugin.id}`)"
                @change="onUpdateFile($event, selectedPlugin.id)"
              />
              <span v-if="isBusy(`update:${selectedPlugin.id}`)" class="plugin-spinner"></span>
              <span>{{ t('settings.plugins.update') }}</span>
            </label>
            <button
              v-if="selectedPlugin.installed"
              class="plugin-action-btn plugin-danger"
              :disabled="isBusy(selectedPlugin.id)"
              @click="onUninstall(selectedPlugin.id)"
            >
              {{ t('settings.plugins.uninstall') }}
            </button>
            <a
              v-if="selectedPlugin.homepage"
              :href="selectedPlugin.homepage"
              target="_blank"
              class="plugin-link"
            >
              {{ t('settings.plugins.viewOnGithub') }}
            </a>
          </div>

          <p v-if="selectedPlugin.description" class="plugin-detail-desc">
            {{
              localeIs(locale, 'zh') && selectedPlugin.descriptionZh
                ? selectedPlugin.descriptionZh
                : selectedPlugin.description
            }}
          </p>
          <p v-if="selectedPlugin.error" class="plugin-card-error">{{ selectedPlugin.error }}</p>

          <div v-if="selectedPlugin.permissions.length" class="plugin-detail-section">
            <div class="plugin-detail-section-title">{{ t('settings.plugins.permissions') }}</div>
            <div class="plugin-permissions">
              <code v-for="permission in selectedPlugin.permissions" :key="permission">{{
                permission
              }}</code>
            </div>
          </div>

          <div v-if="selectedPlugin.overlays.length" class="plugin-detail-section">
            <div class="plugin-detail-section-title">{{ t('settings.plugins.overlays') }}</div>
            <div class="plugin-permissions">
              <label
                v-for="oid in selectedPlugin.overlays"
                :key="oid"
                class="plugin-toggle-inline"
                :title="oid"
              >
                <input
                  type="checkbox"
                  :checked="!hiddenOverlayIncludes(oid)"
                  @change="onToggleOverlay(oid, ($event.target as HTMLInputElement).checked)"
                />
                <span>{{ overlayName(oid) }}</span>
              </label>
            </div>
          </div>

          <div
            v-if="selectedPlugin.installed && selectedPlugin.hasComponent"
            class="plugin-detail-section"
          >
            <div class="plugin-detail-section-title">{{ t('plugin.preferences') }}</div>
            <div class="plugin-prefs-panel plugin-detail-prefs">
              <label class="plugin-toggle-inline" :title="t('plugin.showInToolbar')">
                <input
                  type="checkbox"
                  :checked="!hiddenToolbarIncludes(selectedPlugin.id)"
                  @change="
                    toggleToolbarVisible(
                      selectedPlugin.id,
                      ($event.target as HTMLInputElement).checked
                    )
                  "
                />
                <span>{{ t('plugin.showInToolbar') }}</span>
              </label>
              <label class="plugin-toggle-inline plugin-open-mode">
                <span>{{ t('plugin.openMode') }}</span>
                <select
                  class="plugin-open-mode-select"
                  :value="openModeOf(selectedPlugin.id)"
                  @change="
                    onOpenModeChange(selectedPlugin.id, ($event.target as HTMLSelectElement).value)
                  "
                >
                  <option value="tab">{{ t('plugin.openMode.tab') }}</option>
                  <option value="floating">{{ t('plugin.openMode.floating') }}</option>
                  <option value="pane">{{ t('plugin.openMode.pane') }}</option>
                </select>
              </label>
              <div
                v-if="openModeOf(selectedPlugin.id) === 'floating'"
                class="plugin-float-opacity-row"
              >
                <span class="plugin-float-opacity-label">{{ t('plugin.floatOpacity') }}</span>
                <input
                  type="range"
                  min="0.3"
                  max="1"
                  step="0.05"
                  class="plugin-float-opacity-range"
                  :value="floatOpacityOf(selectedPlugin.id)"
                  @input="
                    onFloatOpacityInput(
                      selectedPlugin.id,
                      ($event.target as HTMLInputElement).value
                    )
                  "
                  @change="onFloatOpacityCommit"
                />
                <span class="plugin-float-opacity-val"
                  >{{ floatOpacityPercent(selectedPlugin.id) }}%</span
                >
              </div>
            </div>
          </div>

          <div v-if="selectedPlugin.marketEntry" class="plugin-detail-section">
            <div class="plugin-detail-section-title">README</div>
            <div class="plugin-detail-readme">
              <div v-if="readmeLoading" class="plugin-readme-loading">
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
        </div>
      </section>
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
import PluginIcon from '../plugin/PluginIcon.vue'
import { localeIs, useI18n } from '../../composables/settings/useI18n'
import { describeRequestError } from '../../utils/httpError'
import { usePluginLoader } from '../../composables/plugin/usePluginLoader'
import { usePluginOverlaysStore } from '../../stores/pluginOverlays'
import { useMarketplace, type MarketPlugin } from '../../composables/plugin/useMarketplace'
import { hasHostPluginView } from '../../utils/systemPluginIds'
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

interface PluginListItem {
  id: string
  name: string
  icon?: string
  version: string
  description?: string
  author?: string
  category?: string
  installed: boolean
  installedVersion?: string
  hasUpdate: boolean
  compatible: boolean
  isDevLink: boolean
  state?: string
  error?: string
}

interface PluginDetail {
  id: string
  name: string
  icon?: string
  version: string
  description?: string
  descriptionZh?: string
  author?: string
  homepage?: string
  category?: string
  installed: boolean
  installedVersion?: string
  hasUpdate: boolean
  compatible: boolean
  isDevLink: boolean
  state?: string
  error?: string
  permissions: string[]
  overlays: string[]
  hasComponent: boolean
  marketEntry?: MarketPlugin
}

const tab = ref<'market' | 'installed'>('market')
const selectedId = ref<string | null>(null)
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

const readmeCache = ref<Map<string, string | null>>(new Map())
const readmeLoadingId = ref<string | null>(null)

const settingsPlugins = computed(() =>
  Array.from(loadedPlugins.values())
    .map((p) => {
      const hasComponent = !!p.exports?.component || hasHostPluginView(p.id)
      return {
        id: p.id,
        name: p.manifest.name,
        icon: p.manifest.icon,
        version: p.manifest.version,
        description: p.manifest.description,
        state: p.state,
        error: p.error,
        hasComponent,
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

const listQuery = computed({
  get: () => (tab.value === 'market' ? marketQuery.value : installedQuery.value),
  set: (value: string) => {
    if (tab.value === 'market') marketQuery.value = value
    else installedQuery.value = value
  },
})

const listCategory = computed({
  get: () => (tab.value === 'market' ? marketCategory.value : installedCategory.value),
  set: (value: string) => {
    if (tab.value === 'market') marketCategory.value = value
    else installedCategory.value = value
  },
})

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

const activeListItems = computed<PluginListItem[]>(() => {
  if (tab.value === 'market') {
    return filteredMarketPlugins.value.map((mp) => {
      const installed = settingsPlugins.value.find((p) => p.id === mp.id)
      return {
        id: mp.id,
        name: mp.name,
        icon: installed?.icon ?? mp.icon,
        version: mp.version,
        description:
          localeIs(locale.value, 'zh') && mp.description_zh ? mp.description_zh : mp.description,
        author: mp.author,
        category: mp.category,
        installed: !!installed,
        installedVersion: installed?.version ?? mp.installed_version,
        hasUpdate: mp.has_update,
        compatible: mp.compatible,
        isDevLink: installed?.isDevLink ?? false,
        state: installed?.state,
        error: installed?.error,
      }
    })
  }
  return filteredSettingsPlugins.value.map((p) => ({
    id: p.id,
    name: p.name,
    icon: p.icon,
    version: p.version,
    description: p.description,
    category: p.category,
    installed: true,
    installedVersion: p.version,
    hasUpdate: !!p.marketEntry?.has_update,
    compatible: p.marketEntry?.compatible ?? true,
    isDevLink: p.isDevLink ?? false,
    state: p.state,
    error: p.error,
  }))
})

const selectedPlugin = computed<PluginDetail | null>(() => {
  const id = selectedId.value
  if (!id) return null
  const market = marketPlugins.value.find((p) => p.id === id)
  const installed = settingsPlugins.value.find((p) => p.id === id)
  if (!market && !installed) return null
  const installedVersion = installed?.version ?? market?.installed_version
  return {
    id,
    name: market?.name ?? installed!.name,
    icon: installed?.icon ?? market?.icon,
    version: market?.version ?? installed!.version,
    description: market?.description ?? installed?.description,
    descriptionZh: market?.description_zh,
    author: market?.author,
    homepage: market?.homepage,
    category: market?.category ?? installed?.category,
    installed: !!installed,
    installedVersion,
    hasUpdate: !!market?.has_update,
    compatible: market?.compatible ?? true,
    isDevLink: installed?.isDevLink ?? false,
    state: installed?.state,
    error: installed?.error,
    permissions: installed?.permissions ?? [],
    overlays: installed?.overlays ?? [],
    hasComponent: installed?.hasComponent ?? false,
    marketEntry: market ?? installed?.marketEntry,
  }
})

const readmePluginId = computed(() =>
  selectedPlugin.value?.marketEntry ? selectedPlugin.value.id : null
)
const readmeLoading = computed(
  () => !!readmePluginId.value && readmeLoadingId.value === readmePluginId.value
)
const readmeHtmlContent = computed(() => {
  const id = readmePluginId.value
  return id ? (readmeCache.value.get(id) ?? null) : null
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
  selectedId.value = null
}

function selectPlugin(id: string) {
  selectedId.value = id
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

async function loadReadme(id: string) {
  if (readmeCache.value.has(id)) return
  readmeLoadingId.value = id
  try {
    const md = await fetchReadme(id)
    const html = md ? await renderMarkdown(md) : null
    readmeCache.value = new Map([...readmeCache.value, [id, html]])
  } catch {
    readmeCache.value = new Map([...readmeCache.value, [id, null]])
  } finally {
    if (readmeLoadingId.value === id) readmeLoadingId.value = null
  }
}

watch(readmePluginId, (id) => {
  if (id) void loadReadme(id)
})

async function onMarketInstall(mp: MarketPlugin) {
  let result = await installFromMarket(mp)
  if (result.permissions && (await confirmNativePermissions(result.permissions))) {
    result = await installFromMarket(mp, true)
  }
  if (result.ok) {
    setStatus(`Installed ${mp.name} v${mp.version}`, true)
    await loadAll()
    await fetchMarket()
  } else {
    setStatus(result.error || 'Install failed', false)
  }
}

function onSelectedMarketInstall() {
  const mp = selectedPlugin.value?.marketEntry
  if (mp) void onMarketInstall(mp)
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
