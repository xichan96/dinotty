<template>
  <CollapsibleSection :title="t('settings.group.advancedSecurity')" level="section">
    <section class="settings-section">
      <h3>{{ t('settings.ipWhitelist') }}</h3>
      <div v-for="(ip, idx) in settings.ip_whitelist" :key="idx" class="ip-row">
        <span class="ip-text">{{ ip }}</span>
        <button
          class="icon-btn danger"
          :aria-label="t('settings.ipWhitelist.remove')"
          @click="removeIp(idx)"
        >
          <X :size="14" />
        </button>
      </div>
      <div class="ip-row mt-8">
        <input
          v-model="newIp"
          type="text"
          class="token-input"
          :placeholder="t('settings.ipWhitelist.placeholder')"
          @keydown.enter="addIp"
        />
        <button class="icon-btn" @click="addIp">{{ t('settings.ipWhitelist.add') }}</button>
      </div>
      <p class="settings-hint">{{ t('settings.ipWhitelist.hint') }}</p>
    </section>

    <section class="settings-section">
      <h3>{{ t('security.authConfig') }}</h3>

      <div class="settings-row">
        <label>{{ t('security.loginMethod') }}</label>
        <SegmentedControl
          class="login-method-control"
          data-setting="auth.login_method"
          :model-value="loginMethodValue"
          :options="loginMethodOptions"
          :aria-label="t('security.loginMethod')"
          @update:model-value="onLoginMethodChange"
        />
      </div>
      <p v-if="!hasCodeSubscriber" class="settings-hint">
        {{ t('security.loginMethodNoSubscriberHint') }}
      </p>
      <p v-else class="settings-hint">
        {{ t('security.loginMethodHint') }}
      </p>

      <div v-if="showConfirmDialog" class="login-method-confirm">
        <p class="confirm-title">{{ t('security.loginMethodConfirmTitle') }}</p>
        <p class="confirm-body">{{ t('security.loginMethodConfirmBody') }}</p>
        <label class="confirm-checkbox">
          <input v-model="confirmAcknowledged" type="checkbox" />
          <span>{{ t('security.loginMethodConfirmAck') }}</span>
        </label>
        <div class="confirm-actions">
          <button class="icon-btn" @click="cancelLoginMethodChange">
            {{ t('security.loginMethodConfirmCancel') }}
          </button>
          <button
            class="icon-btn"
            :disabled="!confirmAcknowledged"
            @click="confirmLoginMethodChange"
          >
            {{ t('security.loginMethodConfirmApply') }}
          </button>
        </div>
      </div>

      <div class="settings-row mt-12">
        <label>{{ t('security.lockoutStrategy') }}</label>
        <select v-model="settings.auth.lockout_strategy" @change="saveSettings()">
          <option value="ip">IP</option>
          <option value="global">Global</option>
          <option value="off">Off</option>
        </select>
      </div>

      <template v-if="settings.auth.lockout_strategy === 'ip'">
        <div class="settings-row">
          <label>{{ t('security.lockoutMaxFailures') }}</label>
          <input
            v-model.number="settings.auth.lockout_max_failures"
            type="number"
            min="1"
            max="100"
            class="settings-input-number"
            @change="saveSettings()"
          />
        </div>
        <div class="settings-row">
          <label>{{ t('security.lockoutSecs') }}</label>
          <input
            v-model.number="settings.auth.lockout_secs"
            type="number"
            min="10"
            max="3600"
            class="settings-input-number"
            @change="saveSettings()"
          />
        </div>
      </template>

      <template v-if="settings.auth.lockout_strategy === 'global'">
        <div class="settings-row">
          <label>{{ t('security.globalLockoutMaxFailures') }}</label>
          <input
            v-model.number="settings.auth.global_lockout_max_failures"
            type="number"
            min="1"
            max="1000"
            class="settings-input-number"
            @change="saveSettings()"
          />
        </div>
        <div class="settings-row">
          <label>{{ t('security.globalLockoutSecs') }}</label>
          <input
            v-model.number="settings.auth.global_lockout_secs"
            type="number"
            min="10"
            max="86400"
            class="settings-input-number"
            @change="saveSettings()"
          />
        </div>
      </template>

      <div class="settings-row mt-8">
        <label>{{ t('security.allowedOrigins') }}</label>
      </div>
      <textarea
        class="config-textarea"
        :value="settings.auth.allowed_origins.join('\n')"
        :placeholder="t('security.allowedOriginsPlaceholder')"
        rows="3"
        @input="onAllowedOriginsInput"
      ></textarea>
      <p class="settings-hint">{{ t('security.allowedOriginsHint') }}</p>

      <div class="settings-row mt-8">
        <label>{{ t('security.trustedProxies') }}</label>
      </div>
      <textarea
        class="config-textarea"
        :value="settings.auth.trusted_proxies.join('\n')"
        :placeholder="t('security.trustedProxiesPlaceholder')"
        rows="3"
        @input="onTrustedProxiesInput"
      ></textarea>
      <p class="settings-hint">{{ t('security.trustedProxiesHint') }}</p>

      <div class="settings-row mt-8">
        <label>{{ t('security.previewAllowExternal') }}</label>
        <label class="toggle">
          <input
            v-model="settings.preview.allow_external"
            type="checkbox"
            @change="saveSettings()"
          />
          <span class="toggle-track"><span class="toggle-thumb"></span></span>
        </label>
      </div>
      <p class="settings-hint">{{ t('security.previewAllowExternalHint') }}</p>
    </section>
  </CollapsibleSection>
</template>

<script setup lang="ts">
import { X } from 'lucide-vue-next'
import CollapsibleSection from './CollapsibleSection.vue'
import SegmentedControl from '../ui/SegmentedControl.vue'
import type { useGeneralSecuritySettings } from '../../composables/settings/useGeneralSecuritySettings'

const props = defineProps<{
  security: ReturnType<typeof useGeneralSecuritySettings>
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  settings: any
  saveSettings: () => unknown
  t: (key: string) => string
}>()

const {
  newIp,
  onAllowedOriginsInput,
  onTrustedProxiesInput,
  addIp,
  removeIp,
  hasCodeSubscriber,
  showConfirmDialog,
  confirmAcknowledged,
  loginMethodValue,
  loginMethodOptions,
  onLoginMethodChange,
  cancelLoginMethodChange,
  confirmLoginMethodChange,
} = props.security
const { settings, saveSettings, t } = props
</script>
