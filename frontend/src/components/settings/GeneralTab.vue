<template>
  <div>
    <div class="settings-group">
      <h3 class="settings-group-title">{{ t('settings.group.connection') }}</h3>

      <section class="settings-section">
        <h3>{{ t('settings.accessUrl') }}</h3>
        <div class="access-url-row" data-tour="access-url">
          <div class="access-url-display">
            <span class="access-url-text">{{ accessUrl }}</span>
            <button class="access-url-copy" :title="t('settings.copyUrl')" @click="copyAccessUrl()">
              <Check v-if="copied" :size="14" /><Copy v-else :size="14" />
            </button>
          </div>
          <div v-if="accessUrl" class="qr-code-wrap">
            <canvas ref="qrCanvasRef"></canvas>
          </div>
        </div>
      </section>

      <section class="settings-section">
        <h3>{{ t('settings.token') }}</h3>
        <div class="token-row">
          <input
            ref="tokenInputRef"
            :type="tokenVisible ? 'text' : 'password'"
            :value="tokenEditing ? customToken : currentToken"
            :readonly="!tokenEditing"
            class="token-input"
            :placeholder="tokenEditing ? t('settings.token.custom') : ''"
            @input="customToken = ($event.target as HTMLInputElement).value"
          />
          <button
            class="icon-btn"
            :title="tokenVisible ? t('settings.token.hide') : t('settings.token.show')"
            @click="tokenVisible = !tokenVisible"
          >
            <EyeOff v-if="tokenVisible" :size="14" /><Eye v-else :size="14" />
          </button>
          <template v-if="!tokenEditing">
            <button class="icon-btn" :title="t('settings.token.copy')" @click="copyToken()">
              <Check v-if="tokenCopied" :size="14" /><Copy v-else :size="14" />
            </button>
            <button class="icon-btn" :title="t('settings.token.edit')" @click="startEditToken()">
              <Pencil :size="14" />
            </button>
            <button
              class="icon-btn danger"
              :title="t('settings.token.regenerate')"
              @click="regenerateToken()"
            >
              <RefreshCw :size="14" />
            </button>
          </template>
          <template v-else>
            <button
              class="icon-btn"
              :disabled="customToken.trim().length < 8 || tokenSaving"
              :title="t('settings.token.save')"
              @click="saveToken()"
            >
              <Save :size="14" />
            </button>
            <button class="icon-btn" :title="t('settings.token.cancel')" @click="cancelEditToken()">
              <X :size="14" />
            </button>
          </template>
        </div>
        <p v-if="tokenError" class="token-error">{{ tokenError }}</p>
      </section>
    </div>

    <div class="settings-group">
      <h3 class="settings-group-title">{{ t('settings.group.interface') }}</h3>

      <section class="settings-section">
        <h3>{{ t('settings.language') }}</h3>
        <div class="settings-row">
          <select
            v-model="settings.locale"
            class="shortcut-input"
            style="flex: 1"
            @change="saveSettings()"
          >
            <option value="auto">{{ t('settings.lang.auto') }}</option>
            <option value="zh">{{ t('settings.lang.zh') }}</option>
            <option value="en">{{ t('settings.lang.en') }}</option>
            <!-- Installed packs. Listed by their own endonym, never translated. -->
            <option v-for="cover in installedLocales" :key="cover.tag" :value="cover.tag">
              {{ cover.name }}
            </option>
            <!-- Keep the current value addressable when its pack is gone. -->
            <option v-if="orphanLocale" :value="orphanLocale">{{ orphanLocale }}</option>
          </select>
        </div>

        <div class="settings-row lang-packs-head">
          <h4 class="lang-packs-title">{{ t('settings.lang.packs') }}</h4>
          <div class="lang-pack-actions">
            <!-- A picked file is posted straight through as the request body, so
                 no FormData assembly is needed on either side. -->
            <input
              ref="packInput"
              class="lang-pack-file"
              type="file"
              accept=".json,application/json"
              @change="onPackFile"
            />
            <button
              class="shortcut-btn"
              :disabled="localePacks.importing"
              @click="packInput?.click()"
            >
              {{ localePacks.importing ? t('settings.lang.importing') : t('settings.lang.import') }}
            </button>
            <button class="shortcut-btn" :disabled="localePacks.loading" @click="reloadLocalePacks">
              {{ localePacks.loading ? t('settings.lang.reloading') : t('settings.lang.reload') }}
            </button>
            <button class="shortcut-btn" @click="toggleRegistry">
              {{
                registryOpen ? t('settings.lang.registry.hide') : t('settings.lang.registry.browse')
              }}
            </button>
          </div>
        </div>
        <p class="settings-hint">{{ t('settings.lang.packsHint') }}</p>

        <p v-if="localePacks.lastError" class="lang-pack-error">
          {{ t('settings.lang.loadFailed') }}
        </p>
        <p v-else-if="localePacks.covers.length === 0" class="settings-hint">
          {{ t('settings.lang.none') }}
        </p>
        <div v-else class="lang-pack-list">
          <div v-for="cover in localePacks.covers" :key="cover.file" class="lang-pack-row">
            <div class="lang-pack-head">
              <span class="lang-pack-name">{{ cover.name }}</span>
              <span class="lang-pack-tag">{{ cover.tag }}</span>
              <span class="lang-pack-coverage">{{
                t('settings.lang.coverage', { percent: cover.percent })
              }}</span>
              <button
                class="shortcut-btn lang-pack-remove"
                :disabled="localePacks.removing === cover.tag"
                @click="removePack(cover.tag, cover.name)"
              >
                {{
                  localePacks.removing === cover.tag
                    ? t('settings.lang.removing')
                    : t('settings.lang.remove')
                }}
              </button>
            </div>
            <p class="settings-hint">
              {{
                t('settings.lang.coverageDetail', {
                  translated: cover.translated,
                  total: cover.total,
                })
              }}
            </p>
            <p v-if="cover.outdated" class="lang-pack-warn">
              {{ t('settings.lang.outdated', { version: cover.minAppVersion ?? '' }) }}
            </p>
            <p v-if="cover.unknownKeys > 0" class="settings-hint">
              {{ t('settings.lang.unknownKeys', { count: cover.unknownKeys }) }}
            </p>
            <p v-if="cover.dropped > 0" class="lang-pack-warn">
              {{ t('settings.lang.droppedKeys', { count: cover.dropped }) }}
            </p>
          </div>
        </div>
        <p v-if="packError" class="lang-pack-error">{{ packError }}</p>
        <p v-for="pack in localePacks.rejected" :key="pack.file" class="lang-pack-warn">
          {{ t('settings.lang.invalidPack', { file: pack.file }) }} — {{ pack.errors.join('; ') }}
        </p>

        <!-- The registry the *server* is configured with. Nothing is fetched
             until this is opened, because most instances have none. -->
        <template v-if="registryOpen">
          <div class="settings-row lang-packs-head">
            <h4 class="lang-packs-title">{{ t('settings.lang.registry') }}</h4>
            <div class="lang-pack-actions">
              <button
                class="shortcut-btn"
                :disabled="localePacks.registryLoading"
                @click="loadRegistry()"
              >
                {{
                  localePacks.registryLoading
                    ? t('settings.lang.registry.loading')
                    : t('settings.lang.registry.reload')
                }}
              </button>
            </div>
          </div>
          <p class="settings-hint">{{ t('settings.lang.registry.hint') }}</p>

          <p v-if="localePacks.registryError" class="lang-pack-error">
            {{ localePacks.registryError }}
          </p>
          <p v-else-if="localePacks.registryEntries.length === 0" class="settings-hint">
            {{ t('settings.lang.registry.empty') }}
          </p>
          <div v-else class="lang-pack-list">
            <div
              v-for="entry in localePacks.registryEntries"
              :key="entry.tag"
              class="lang-pack-row"
            >
              <div class="lang-pack-head">
                <span class="lang-pack-name">{{ entry.name }}</span>
                <span class="lang-pack-tag">{{ entry.tag }}</span>
                <span v-if="entry.version" class="lang-pack-coverage">{{ entry.version }}</span>
                <span v-if="installedTags.has(entry.tag)" class="lang-pack-installed">
                  {{ t('settings.lang.registry.installed') }}
                </span>
                <button
                  v-else
                  class="shortcut-btn lang-pack-remove"
                  :disabled="localePacks.installingTag !== null"
                  @click="installPack(entry)"
                >
                  {{
                    localePacks.installingTag === entry.tag
                      ? t('settings.lang.registry.installing')
                      : t('settings.lang.registry.install')
                  }}
                </button>
              </div>
            </div>
          </div>
        </template>
      </section>

      <section class="settings-section">
        <h3>{{ t('settings.shell') }}</h3>
        <div class="settings-row">
          <ShellPicker
            :kind="settings.shell"
            :distro="settings.wsl_distro"
            @select="onShellSelection"
          />
        </div>
        <div v-if="settings.shell === 'custom'" class="settings-row">
          <input
            v-model="shellPathInput"
            type="text"
            class="shortcut-input"
            style="flex: 1"
            :placeholder="t('settings.shellPathHint')"
            @blur="commitShellPath"
          />
        </div>
      </section>

      <section class="settings-section">
        <h3>{{ t('settings.newTab') }}</h3>
        <div class="settings-row">
          <label>{{ t('settings.newTab.inheritCwd') }}</label>
          <label class="toggle">
            <input
              v-model="settings.inherit_cwd_for_new_tab"
              type="checkbox"
              data-setting="inherit-cwd-for-new-tab"
              @change="saveSettings()"
            />
            <span class="toggle-track"><span class="toggle-thumb"></span></span>
          </label>
        </div>
        <p class="settings-hint">{{ t('settings.newTab.inheritCwdHint') }}</p>
      </section>

      <section class="settings-section">
        <h3>{{ t('settings.virtualKeyboard') }}</h3>
        <div class="settings-row">
          <label>{{ t('settings.virtualKeyboard.show') }}</label>
          <label class="toggle">
            <input
              v-model="settings.show_virtual_keyboard"
              type="checkbox"
              @change="saveSettings()"
            />
            <span class="toggle-track"><span class="toggle-thumb"></span></span>
          </label>
        </div>
        <p class="settings-hint">{{ t('settings.virtualKeyboard.hint') }}</p>
      </section>

      <section class="settings-section">
        <h3>{{ t('settings.workspaceBadge') }}</h3>
        <SegmentedControl
          class="ws-badge-control"
          data-setting="workspace-badge-mode"
          :model-value="wsBadgeEffective.mode"
          :options="wsBadgeModeOptions"
          :aria-label="t('settings.workspaceBadge.mode')"
          @update:model-value="onWsBadgeModeChange"
        />
        <p class="settings-hint">{{ t('settings.workspaceBadge.hint') }}</p>
      </section>
    </div>

    <div class="settings-group">
      <h3 class="settings-group-title">{{ t('settings.group.previews') }}</h3>

      <section class="settings-section">
        <div class="settings-row">
          <label>{{ t('previewPanel.switchFiles') }}</label>
          <select
            class="shortcut-input"
            style="flex: 1"
            data-setting="preview-open-mode-files"
            :value="previewOpenModeValue('files')"
            @change="onPreviewOpenModeChange('files', ($event.target as HTMLSelectElement).value)"
          >
            <option value="split">{{ t('settings.previewOpenMode.split') }}</option>
            <option value="floating">{{ t('settings.previewOpenMode.floating') }}</option>
            <option v-if="desktopShell" value="window">
              {{ t('settings.previewOpenMode.window') }}
            </option>
          </select>
        </div>
        <div class="settings-row">
          <label>{{ t('previewPanel.switchWeb') }}</label>
          <select
            class="shortcut-input"
            style="flex: 1"
            data-setting="preview-open-mode-web"
            :value="previewOpenModeValue('web')"
            @change="onPreviewOpenModeChange('web', ($event.target as HTMLSelectElement).value)"
          >
            <option value="split">{{ t('settings.previewOpenMode.split') }}</option>
            <option value="floating">{{ t('settings.previewOpenMode.floating') }}</option>
            <option v-if="desktopShell" value="window">
              {{ t('settings.previewOpenMode.window') }}
            </option>
          </select>
        </div>
        <p class="settings-hint">{{ t('settings.previewOpenMode.hint') }}</p>
      </section>
    </div>

    <CollapsibleSection :title="t('settings.group.filesFolders')" level="group">
      <section class="settings-section">
        <div class="settings-row">
          <label>{{ t('settings.uploads.defaultDir') }}</label>
          <div class="upload-dir-control">
            <input
              v-model="settings.default_base_dir"
              class="shortcut-input upload-dir-input"
              placeholder="/Users/me/projects"
              @change="saveSettings()"
            />
            <button v-if="isTauri()" class="icon-btn" type="button" @click="pickDefaultBaseDir()">
              <FolderOpen :size="14" />
              {{ t('settings.uploads.pickDir') }}
            </button>
          </div>
        </div>
        <div class="settings-row">
          <label>{{ t('settings.workspace.defaultRoot') }}</label>
          <div class="upload-dir-control">
            <input
              v-model="settings.default_workspace_root"
              class="shortcut-input upload-dir-input"
              placeholder="/Users/me/projects"
              @change="saveSettings()"
            />
            <button
              v-if="isTauri()"
              class="icon-btn"
              type="button"
              @click="pickDefaultWorkspaceRoot()"
            >
              <FolderOpen :size="14" />
              {{ t('settings.uploads.pickDir') }}
            </button>
          </div>
        </div>
        <p class="settings-hint">{{ t('settings.workspace.defaultRootHint') }}</p>
      </section>
    </CollapsibleSection>

    <div class="settings-group">
      <h3 class="settings-group-title">{{ t('settings.group.behavior') }}</h3>

      <section v-if="autostart.visible.value" class="settings-section" data-testid="autostart-card">
        <h3>{{ t('autostart.title') }}</h3>
        <template v-if="autostart.status.value?.state !== 'onDifferentPath'">
          <div class="settings-row">
            <label>{{ t('autostart.loginLaunch') }}</label>
            <label class="toggle">
              <input
                type="checkbox"
                data-setting="autostart"
                :checked="autostart.status.value?.state === 'onCurrent'"
                :disabled="autostartToggleDisabled"
                @change="onAutostartToggle"
              />
              <span class="toggle-track"><span class="toggle-thumb"></span></span>
            </label>
          </div>
        </template>
        <div v-else class="autostart-actions">
          <button
            v-if="autostart.status.value.canEnable"
            class="icon-btn"
            data-testid="autostart-adopt"
            :disabled="autostart.requesting.value"
            @click="enableAutostart"
          >
            {{ t('autostart.useCurrentFile') }}
          </button>
          <button
            v-if="autostart.status.value.canDisable"
            class="icon-btn danger"
            data-testid="autostart-disable"
            :disabled="autostart.requesting.value"
            @click="disableAutostart"
          >
            {{ t('autostart.disable') }}
          </button>
        </div>
        <p class="settings-hint">{{ t('autostart.hint') }}</p>
        <p v-if="autostart.status.value?.supportReason" class="settings-hint">
          {{ autostartSupportText }}
        </p>
        <p v-if="autostart.status.value?.stateError" class="settings-error">
          {{ autostartStateErrorText }}
        </p>
        <p v-for="warning in displayAutostartWarnings" :key="warning" class="settings-hint">
          {{ t(`autostart.warning.${warning}`) }}
        </p>
        <p v-if="autostart.operationError.value" class="settings-error">
          {{ t(`autostart.operation.${autostart.operationError.value}`) }}
        </p>
      </section>

      <section class="settings-section">
        <h3>{{ t('settings.monitor') }}</h3>
        <div class="settings-row">
          <label>{{ t('settings.monitor.enabled') }}</label>
          <label class="toggle">
            <input v-model="settings.monitor.enabled" type="checkbox" @change="saveSettings()" />
            <span class="toggle-track"><span class="toggle-thumb"></span></span>
          </label>
        </div>
      </section>

      <section class="settings-section">
        <div class="settings-row">
          <label>{{ t('settings.confirmBeforeCloseTab') }}</label>
          <label class="toggle">
            <input
              v-model="settings.confirm_before_close_tab"
              type="checkbox"
              data-setting="confirm-before-close-tab"
              @change="saveSettings()"
            />
            <span class="toggle-track"><span class="toggle-thumb"></span></span>
          </label>
        </div>
        <p class="settings-hint" data-hint="confirm-before-close-tab">
          {{ t('settings.confirmBeforeCloseTabHint') }}
        </p>
        <div class="settings-row">
          <label>{{ t('settings.restoreSessionOnStartup') }}</label>
          <label class="toggle">
            <input
              v-model="settings.restore_session_on_startup"
              type="checkbox"
              data-setting="restore-session-on-startup"
              @change="saveSettings()"
            />
            <span class="toggle-track"><span class="toggle-thumb"></span></span>
          </label>
        </div>
        <p class="settings-hint" data-hint="restore-session-on-startup">
          {{ t('settings.restoreSessionOnStartupHint') }}
        </p>
        <div class="settings-row">
          <label>{{ t('settings.spaceConfirmsDialogs') }}</label>
          <label class="toggle">
            <input
              v-model="settings.space_confirms_dialogs"
              type="checkbox"
              data-setting="space-confirms-dialogs"
              @change="saveSettings()"
            />
            <span class="toggle-track"><span class="toggle-thumb"></span></span>
          </label>
        </div>
        <p class="settings-hint" data-hint="space-confirms-dialogs">
          {{ t('settings.spaceConfirmsDialogsHint') }}
        </p>
      </section>
    </div>
  </div>
</template>

<script setup lang="ts">
import { onBeforeUnmount, onMounted, watch } from 'vue'
import { FolderOpen, Eye, EyeOff, Copy, Check, Pencil, RefreshCw, Save, X } from 'lucide-vue-next'
import { invoke } from '@tauri-apps/api/core'
import { useSettings } from '../../composables/settings/useSettings'
import { useI18n } from '../../composables/settings/useI18n'
import { useIsMobile } from '../../composables/ui/useIsMobile'
import CollapsibleSection from './CollapsibleSection.vue'
import SegmentedControl from '../ui/SegmentedControl.vue'
import ShellPicker from './ShellPicker.vue'
import { isTauri } from '../../composables/app/useTransport'
import { useAutostart } from '../../composables/ui/useAutostart'
import { useAutostartCard } from '../../composables/ui/useAutostartCard'
import { useLocalePackSettings } from '../../composables/settings/useLocalePackSettings'
import { uiConfirm } from '../../composables/ui/useConfirm'
import { onAppForegroundGain } from '../../composables/app/useAppForeground'
import { useGeneralShellAppearance } from '../../composables/ui/useGeneralShellAppearance'
import { useTokenManagement } from '../../composables/settings/useTokenManagement'
import { useAccessUrl } from '../../composables/ui/useAccessUrl'

const emit = defineEmits<{ 'token-changed': [] }>()
const props = withDefaults(defineProps<{ visible?: boolean }>(), { visible: true })
const { settings, saveSettings } = useSettings()
const { t } = useI18n()
const { isMobile } = useIsMobile()
const autostart = useAutostart()

const {
  localePacks,
  loadRegistry,
  installedLocales,
  orphanLocale,
  reloadLocalePacks,
  packInput,
  packError,
  onPackFile,
  registryOpen,
  toggleRegistry,
  installedTags,
  installPack,
  removePack,
} = useLocalePackSettings()

const {
  toggleDisabled: autostartToggleDisabled,
  supportText: autostartSupportText,
  stateErrorText: autostartStateErrorText,
  warnings: displayAutostartWarnings,
  enable: enableAutostart,
  disable: disableAutostart,
  onToggle: onAutostartToggle,
} = useAutostartCard({
  status: autostart.status,
  requesting: autostart.requesting,
  setEnabled: autostart.setEnabled,
  t,
  confirm: (message, options) => uiConfirm(message, options),
})

const stopAutostartFocusRefresh = onAppForegroundGain(() => void autostart.refresh())
onBeforeUnmount(stopAutostartFocusRefresh)

const {
  desktopShell,
  wsBadgeEffective,
  wsBadgeModeOptions,
  onWsBadgeModeChange,
  previewOpenModeValue,
  onPreviewOpenModeChange,
  shellPathInput,
  onShellSelection,
  commitShellPath,
} = useGeneralShellAppearance({ settings, saveSettings, isMobile, t })

async function pickDefaultBaseDir() {
  const dir = await invoke<string | null>('pick_workspace_dir', {
    base: settings.default_base_dir || undefined,
  })
  if (!dir) return
  settings.default_base_dir = dir
  await saveSettings()
}

async function pickDefaultWorkspaceRoot() {
  const dir = await invoke<string | null>('pick_workspace_dir', {
    base: settings.default_workspace_root || undefined,
  })
  if (!dir) return
  settings.default_workspace_root = dir
  await saveSettings()
}

const token = useTokenManagement({ t, onTokenChanged: () => emit('token-changed') })
const {
  currentToken,
  tokenVisible,
  tokenCopied,
  customToken,
  tokenSaving,
  tokenError,
  tokenEditing,
  tokenInputRef,
  copyToken,
  startEditToken,
  cancelEditToken,
  saveToken,
  regenerateToken,
} = token

const accessUrlApi = useAccessUrl({ t })
const { accessUrl, copied, qrCanvasRef, copyAccessUrl, refreshAccessUrl } = accessUrlApi

// SettingsPanel stays mounted, so show-driven refresh is keyed on this tab
// becoming visible rather than on the panel's own open state.
watch(
  () => props.visible,
  (visible) => {
    if (visible) void refreshAccessUrl()
  },
  { immediate: true }
)

onMounted(async () => {
  await autostart.refresh()
})
</script>

<style scoped src="./GeneralTab.css"></style>
