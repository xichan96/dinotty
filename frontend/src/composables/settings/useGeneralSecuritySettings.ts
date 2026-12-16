// General settings: IP whitelist / trusted proxies / allowed origins and the
// login-method switch with its verification-code-subscriber guard.
import { computed, ref } from 'vue'
import { authFetch, apiUrl } from '../shared/apiBase'

type LoginMethod = 'token' | 'verification_code'

export interface GeneralSecurityDeps {
  settings: {
    auth: { allowed_origins: string[]; trusted_proxies: string[]; login_method: LoginMethod }
    ip_whitelist: string[]
  }
  saveSettings: () => unknown
  t: (key: string) => string
  toast: { error: (message: string) => void }
}

export function useGeneralSecuritySettings(deps: GeneralSecurityDeps) {
  const { settings, t, toast } = deps
  const newIp = ref('')

  function onAllowedOriginsInput(e: Event) {
    const val = (e.target as HTMLTextAreaElement).value
    settings.auth.allowed_origins = val
      .split('\n')
      .map((s) => s.trim())
      .filter(Boolean)
    deps.saveSettings()
  }

  function onTrustedProxiesInput(e: Event) {
    const val = (e.target as HTMLTextAreaElement).value
    settings.auth.trusted_proxies = val
      .split('\n')
      .map((s) => s.trim())
      .filter(Boolean)
    deps.saveSettings()
  }

  function addIp() {
    const val = newIp.value.trim()
    if (!val) return
    if (!settings.ip_whitelist.includes(val)) settings.ip_whitelist.push(val)
    newIp.value = ''
  }

  function removeIp(idx: number | string) {
    settings.ip_whitelist.splice(Number(idx), 1)
  }

  const hasCodeSubscriber = ref(true)
  const showConfirmDialog = ref(false)
  const confirmAcknowledged = ref(false)
  const pendingLoginMethod = ref<LoginMethod>('token')
  const loginMethodValue = ref<LoginMethod>('token')

  const loginMethodOptions = computed(() => [
    { value: 'token', label: t('security.loginMethodToken') },
    { value: 'verification_code', label: t('security.loginMethodVerificationCode') },
  ])

  async function refreshHasSubscriber() {
    try {
      const res = await authFetch(
        apiUrl('/api/plugins/events/has-subscriber?event=auth.verification_code')
      )
      if (!res.ok) return
      const data = await res.json()
      hasCodeSubscriber.value = !!data.has_subscriber
    } catch {
      hasCodeSubscriber.value = true
    }
  }

  function onLoginMethodChange(next: string) {
    const current = settings.auth.login_method
    if (next === current) return
    if (next === 'token') {
      settings.auth.login_method = 'token'
      loginMethodValue.value = 'token'
      deps.saveSettings()
      return
    }
    if (next === 'verification_code') {
      if (!hasCodeSubscriber.value) {
        toast.error(t('security.loginMethodNoSubscriberHint'))
        loginMethodValue.value = current
        return
      }
      pendingLoginMethod.value = 'verification_code'
      confirmAcknowledged.value = false
      showConfirmDialog.value = true
      loginMethodValue.value = current
      return
    }
    loginMethodValue.value = current
  }

  function cancelLoginMethodChange() {
    showConfirmDialog.value = false
    pendingLoginMethod.value = 'token'
    confirmAcknowledged.value = false
    loginMethodValue.value = settings.auth.login_method
  }

  function confirmLoginMethodChange() {
    if (!confirmAcknowledged.value) return
    settings.auth.login_method = pendingLoginMethod.value
    loginMethodValue.value = pendingLoginMethod.value
    deps.saveSettings()
    showConfirmDialog.value = false
  }

  function syncLoginMethod() {
    loginMethodValue.value = settings.auth.login_method
  }

  return {
    newIp,
    onAllowedOriginsInput,
    onTrustedProxiesInput,
    addIp,
    removeIp,
    hasCodeSubscriber,
    showConfirmDialog,
    confirmAcknowledged,
    pendingLoginMethod,
    loginMethodValue,
    loginMethodOptions,
    refreshHasSubscriber,
    onLoginMethodChange,
    cancelLoginMethodChange,
    confirmLoginMethodChange,
    syncLoginMethod,
  }
}
