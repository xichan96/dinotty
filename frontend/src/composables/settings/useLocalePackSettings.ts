// Locale-pack actions for the General settings tab: import/remove, the opt-in
// registry list, and the language-picker state derived from installed packs.
// The pack store and HTTP live in `useLocalePacks`; this only sequences them
// with confirmation and toast text.
import { computed, ref } from 'vue'
import { useI18n } from './useI18n'
import { useToast } from 'vue-toastification'
import { useSettings } from './useSettings'
import { uiConfirm } from '../ui/useConfirm'
import {
  installFromRegistry,
  installLocalePack,
  loadLocalePacks,
  loadRegistry,
  localePacks,
  removeLocalePack,
  type RegistryEntry,
} from './useLocalePacks'

export function useLocalePackSettings() {
  const { settings } = useSettings()
  const { t } = useI18n()
  const toast = useToast()

  /** Packs that can be selected right now (builtin en/zh are not packs). */
  const installedLocales = computed(() =>
    localePacks.covers.filter((cover) => cover.tag !== 'en' && cover.tag !== 'zh')
  )

  /**
   * The current locale when no pack offers it any more — the pack was deleted
   * while selected. Kept so the picker shows what is stored instead of
   * silently falling back.
   */
  const orphanLocale = computed(() => {
    const current = settings.locale
    if (!current || current === 'auto') return ''
    if (current === 'en' || current === 'zh') return ''
    if (installedLocales.value.some((cover) => cover.tag === current)) return ''
    return current
  })

  async function reloadLocalePacks() {
    await loadLocalePacks()
    toast.success(t('settings.lang.reloaded'))
  }

  const packInput = ref<HTMLInputElement | null>(null)
  /** Last install/remove failure, shown under the list until the next action. */
  const packError = ref('')

  async function onPackFile(event: Event) {
    const input = event.target as HTMLInputElement
    const file = input.files?.[0]
    // Reset first: picking the same file twice must still fire `change`,
    // which matters right after fixing a pack the server rejected.
    input.value = ''
    if (!file) return

    packError.value = ''
    const result = await installLocalePack(await file.text(), file.name)
    if (result.ok) {
      toast.success(t('settings.lang.imported', { name: result.name, count: result.count }))
      return
    }
    packError.value = t('settings.lang.importFailed', { error: result.error })
    toast.error(packError.value)
  }

  /** Registry is opt-in: nothing is fetched until the section is opened. */
  const registryOpen = ref(false)

  async function toggleRegistry() {
    registryOpen.value = !registryOpen.value
    if (registryOpen.value && !localePacks.registryLoaded) await loadRegistry()
  }

  const installedTags = computed(() => new Set(localePacks.covers.map((cover) => cover.tag)))

  async function installPack(entry: RegistryEntry) {
    packError.value = ''
    const result = await installFromRegistry(entry)
    if (result.ok) {
      toast.success(
        t('settings.lang.registry.installedToast', { name: result.name, count: result.count })
      )
      return
    }
    packError.value = t('settings.lang.registry.installFailed', { error: result.error })
    toast.error(packError.value)
  }

  async function removePack(tag: string, name: string) {
    const confirmed = await uiConfirm(t('settings.lang.confirmRemove', { name }))
    if (!confirmed) return

    packError.value = ''
    const result = await removeLocalePack(tag)
    if (result.ok) {
      toast.success(t('settings.lang.removed', { name }))
      return
    }
    packError.value = t('settings.lang.removeFailed', { error: result.error })
    toast.error(packError.value)
  }

  return {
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
  }
}
