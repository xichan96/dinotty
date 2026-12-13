import { beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  installLocalePack: vi.fn(),
  installFromRegistry: vi.fn(),
  loadLocalePacks: vi.fn(),
  loadRegistry: vi.fn(),
  removeLocalePack: vi.fn(),
  confirm: vi.fn(),
  toastSuccess: vi.fn(),
  toastError: vi.fn(),
}))

const packs = vi.hoisted(() => ({
  covers: [] as Array<{ tag: string }>,
  registryLoaded: false,
}))

const settingsState = vi.hoisted(() => ({ locale: 'en' }))

vi.mock('../composables/settings/useLocalePacks', () => ({
  localePacks: packs,
  installLocalePack: mocks.installLocalePack,
  installFromRegistry: mocks.installFromRegistry,
  loadLocalePacks: mocks.loadLocalePacks,
  loadRegistry: mocks.loadRegistry,
  removeLocalePack: mocks.removeLocalePack,
}))

vi.mock('../composables/settings/useSettings', () => ({
  useSettings: () => ({ settings: settingsState }),
}))

vi.mock('../composables/settings/useI18n', () => ({
  useI18n: () => ({
    t: (key: string, args?: Record<string, unknown>) => `${key}:${JSON.stringify(args ?? {})}`,
  }),
}))

vi.mock('../composables/ui/useConfirm', () => ({
  uiConfirm: mocks.confirm,
}))

vi.mock('vue-toastification', () => ({
  useToast: () => ({ success: mocks.toastSuccess, error: mocks.toastError }),
}))

import { useLocalePackSettings } from '../composables/settings/useLocalePackSettings'

function fileEvent(text: string, name: string): { event: Event; input: HTMLInputElement } {
  const file = new File([text], name, { type: 'application/json' })
  const input = document.createElement('input')
  Object.defineProperty(input, 'files', { value: [file], configurable: true })
  const event = { target: input } as unknown as Event
  return { event, input }
}

describe('useLocalePackSettings', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    packs.covers = []
    packs.registryLoaded = false
    settingsState.locale = 'en'
    mocks.installLocalePack.mockResolvedValue({ ok: true, name: 'fr', count: 10 })
    mocks.installFromRegistry.mockResolvedValue({ ok: true, name: 'de', count: 12 })
    mocks.removeLocalePack.mockResolvedValue({ ok: true })
    mocks.confirm.mockResolvedValue(true)
  })

  it('lists only non-builtin packs', () => {
    packs.covers = [{ tag: 'en' }, { tag: 'zh' }, { tag: 'fr' }]
    const { installedLocales } = useLocalePackSettings()
    expect(installedLocales.value.map((c) => c.tag)).toEqual(['fr'])
  })

  it('keeps a selected locale visible when its pack is gone', () => {
    settingsState.locale = 'fr'
    expect(useLocalePackSettings().orphanLocale.value).toBe('fr')

    packs.covers = [{ tag: 'fr' }]
    expect(useLocalePackSettings().orphanLocale.value).toBe('')
    settingsState.locale = 'en'
    expect(useLocalePackSettings().orphanLocale.value).toBe('')
    settingsState.locale = 'auto'
    expect(useLocalePackSettings().orphanLocale.value).toBe('')
  })

  it('imports a pack file and toasts the count', async () => {
    const { onPackFile, packError } = useLocalePackSettings()
    const { event, input } = fileEvent('{}', 'fr.json')

    await onPackFile(event)

    expect(mocks.installLocalePack).toHaveBeenCalledWith('{}', 'fr.json')
    expect(mocks.toastSuccess).toHaveBeenCalled()
    expect(packError.value).toBe('')
    expect(input.value).toBe('')
  })

  it('keeps a failed import message visible', async () => {
    mocks.installLocalePack.mockResolvedValue({ ok: false, error: 'invalid JSON' })
    const { onPackFile, packError } = useLocalePackSettings()

    await onPackFile(fileEvent('{', 'bad.json').event)

    expect(packError.value).toContain('invalid JSON')
    expect(mocks.toastError).toHaveBeenCalledWith(packError.value)
  })

  it('fetches the registry once, only when opened', async () => {
    const { toggleRegistry, registryOpen } = useLocalePackSettings()

    await toggleRegistry()
    expect(registryOpen.value).toBe(true)
    expect(mocks.loadRegistry).toHaveBeenCalledTimes(1)

    await toggleRegistry()
    expect(registryOpen.value).toBe(false)
    expect(mocks.loadRegistry).toHaveBeenCalledTimes(1)

    packs.registryLoaded = true
    await toggleRegistry()
    expect(mocks.loadRegistry).toHaveBeenCalledTimes(1)
  })

  it('reports registry install failures and records installed tags', async () => {
    packs.covers = [{ tag: 'fr' }]
    const { installPack, installedTags, packError } = useLocalePackSettings()
    expect(installedTags.value.has('fr')).toBe(true)

    mocks.installFromRegistry.mockResolvedValue({ ok: false, error: 'download failed' })
    await installPack({ id: 'de' } as any)
    expect(packError.value).toContain('download failed')
  })

  it('removes a pack only after confirmation', async () => {
    const { removePack } = useLocalePackSettings()

    mocks.confirm.mockResolvedValue(false)
    await removePack('fr', 'French')
    expect(mocks.removeLocalePack).not.toHaveBeenCalled()

    mocks.confirm.mockResolvedValue(true)
    await removePack('fr', 'French')
    expect(mocks.removeLocalePack).toHaveBeenCalledWith('fr')
    expect(mocks.toastSuccess).toHaveBeenCalled()
  })
})
