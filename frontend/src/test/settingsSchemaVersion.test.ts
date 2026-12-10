import { describe, expect, it } from 'vitest'
import { SETTINGS_SCHEMA_VERSION } from '../composables/settings/settingsTypes'

describe('settings schema version', () => {
  // Guardrail: read the contract comment on SETTINGS_SCHEMA_VERSION in
  // settingsTypes.ts before changing this value. It is the client
  // legacy-preservation version that the server's
  // preserve_current_settings_on_legacy_put branches on (<12 / <13 / <14),
  // not the server's CURRENT_SETTINGS_VERSION (16). Bumping it without
  // mirroring the server compatibility logic would let this client overwrite
  // fields it cannot round-trip.
  it('stays at the legacy-preservation version the server understands', () => {
    expect(SETTINGS_SCHEMA_VERSION).toBe(14)
  })
})
