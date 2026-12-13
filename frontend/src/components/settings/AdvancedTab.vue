<template>
  <div>
    <div class="settings-group">
      <h3 class="settings-group-title">{{ t('settings.group.security') }}</h3>
      <AdvancedSecuritySection
        :security="security"
        :settings="settings"
        :save-settings="saveSettings"
        :t="t"
      />
    </div>

    <OpenInterfacesSection />

    <div class="settings-group">
      <h3 class="settings-group-title">{{ t('settings.group.commandLineAgents') }}</h3>
      <CliPathSection />
      <AgentSkillSection />
    </div>

    <div class="settings-group">
      <h3 class="settings-group-title">{{ t('settings.group.storageMaintenance') }}</h3>
      <section class="settings-section">
        <div class="settings-row">
          <label>{{ t('settings.uploads.dir') }}</label>
          <div class="upload-dir-control">
            <input
              v-model="settings.upload_dir"
              class="shortcut-input upload-dir-input"
              data-testid="upload-dir-input"
              :placeholder="uploadDirPlaceholder"
              @change="onUploadSettingsChange()"
              @blur="refreshUploadStatus()"
            />
            <button
              v-if="isTauri()"
              class="icon-btn"
              type="button"
              :disabled="!!uploadBusy"
              @click="pickUploadDir()"
            >
              <FolderOpen :size="14" />
              {{ t('settings.uploads.pickDir') }}
            </button>
          </div>
        </div>
        <p v-if="uploadDirError" class="settings-error" data-testid="upload-dir-error">
          {{ uploadDirError }}
        </p>
        <div class="settings-row">
          <label>{{ t('settings.uploads.capMb') }}</label>
          <input
            v-model.number="settings.upload_cap_mb"
            type="number"
            min="0"
            class="shortcut-input upload-number-input"
            @change="onUploadSettingsChange()"
          />
        </div>
        <div class="settings-row">
          <label>{{ t('settings.uploads.fileCapMb') }}</label>
          <input
            v-model.number="settings.upload_file_cap_mb"
            type="number"
            min="0"
            class="shortcut-input upload-number-input"
            @change="onUploadSettingsChange()"
          />
        </div>
        <div class="settings-row">
          <label>{{ t('settings.uploads.capCount') }}</label>
          <input
            v-model.number="settings.upload_cap_count"
            type="number"
            min="0"
            class="shortcut-input upload-number-input"
            @change="onUploadSettingsChange()"
          />
        </div>
        <div class="upload-actions">
          <button
            class="icon-btn"
            data-testid="restore-upload-default"
            :disabled="!!uploadBusy"
            @click="restoreDefaultUploadDir()"
          >
            <RefreshCw :size="14" />
            {{ t('settings.uploads.restoreDefault') }}
          </button>
          <button class="icon-btn danger" :disabled="!!uploadBusy" @click="clearUploads()">
            {{
              uploadBusy === 'clear' ? t('settings.uploads.clearing') : t('settings.uploads.clear')
            }}
          </button>
          <button
            v-if="uploadStatus.foreign"
            class="icon-btn"
            :disabled="!!uploadBusy"
            @click="adoptUploads()"
          >
            {{
              uploadBusy === 'adopt' ? t('settings.uploads.adopting') : t('settings.uploads.adopt')
            }}
          </button>
        </div>
        <p v-if="!uploadDirError" class="settings-hint">{{ uploadStatusLabel }}</p>
      </section>
    </div>

    <GeneralDiagnosticsSection
      :settings="settings"
      :save-settings="saveSettings"
      :t="t"
      :view-log="viewLog"
      :show-debug-panel="showDebugPanel"
    />

    <!-- Log Viewer Modal -->
    <div v-if="logModalVisible" class="log-modal-overlay" @click.self="logModalVisible = false">
      <div class="log-modal">
        <div class="log-modal-header">
          <h3>{{ t('settings.log.viewTitle') }}</h3>
          <div class="log-modal-actions">
            <button class="icon-btn" @click="refreshLog()">{{ t('settings.log.refresh') }}</button>
            <button class="icon-btn" @click="logModalVisible = false">
              {{ t('settings.log.close') }}
            </button>
          </div>
        </div>
        <pre class="log-content">{{
          logLoading ? t('settings.log.loading') : logContent || t('settings.log.noLog')
        }}</pre>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { onMounted } from 'vue'
import { RefreshCw, FolderOpen } from 'lucide-vue-next'
import { useSettings } from '../../composables/settings/useSettings'
import { useI18n } from '../../composables/settings/useI18n'
import { useToast } from 'vue-toastification'
import { isTauri } from '../../composables/app/useTransport'
import { useUploadManagement } from '../../composables/workspace/useUploadManagement'
import { useAccessUrl } from '../../composables/ui/useAccessUrl'
import { useGeneralSecuritySettings } from '../../composables/settings/useGeneralSecuritySettings'
import { showDebugPanel } from '../../composables/debug/useDebugRecorder'
import OpenInterfacesSection from './OpenInterfacesSection.vue'
import AdvancedSecuritySection from './AdvancedSecuritySection.vue'
import GeneralDiagnosticsSection from './GeneralDiagnosticsSection.vue'
import CliPathSection from './CliPathSection.vue'
import AgentSkillSection from './AgentSkillSection.vue'

const { settings, saveSettings } = useSettings()
const { t } = useI18n()
const toast = useToast()

const upload = useUploadManagement({ settings, saveSettings, toast, t })
const {
  uploadBusy,
  uploadStatus,
  uploadDirError,
  uploadStatusLabel,
  uploadDirPlaceholder,
  refreshUploadStatus,
  onUploadSettingsChange,
  pickUploadDir,
  restoreDefaultUploadDir,
  clearUploads,
  adoptUploads,
} = upload

const { logModalVisible, logContent, logLoading, viewLog, refreshLog } = useAccessUrl({ t })

const security = useGeneralSecuritySettings({ settings, saveSettings, t, toast })

onMounted(() => {
  security.syncLoginMethod()
  void security.refreshHasSubscriber()
})
</script>

<style scoped src="./GeneralTab.css"></style>
