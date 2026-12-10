<template>
  <BaseDialog
    :visible="managerOpen"
    :title="dialogTitle"
    size="xl"
    dialog-class="srv-mgr-dialog"
    :dialog-style="dialogStyle"
    :variant="isMobile ? 'bottom-sheet' : 'modal'"
    @close="requestClose"
  >
    <template v-if="isMobile && mobilePane === 'edit'" #header-leading>
      <button
        class="srv-mgr-back"
        type="button"
        :aria-label="t('server.back')"
        @click="backToMobileList"
      >
        <ArrowLeft :size="20" />
      </button>
    </template>
    <template v-if="isMobile" #header-extra>
      <button
        v-if="mobilePane === 'list' && drafts.length > 1"
        class="srv-mgr-head-action"
        type="button"
        @click="mobilePane = 'reorder'"
      >
        <ArrowUpDown :size="15" />
        <span>{{ t('server.sort') }}</span>
      </button>
      <button
        v-else-if="mobilePane === 'reorder'"
        class="srv-mgr-head-action strong"
        type="button"
        @click="mobilePane = 'list'"
      >
        {{ t('server.done') }}
      </button>
    </template>

    <div class="srv-mgr-shell">
      <p v-if="putError" class="srv-mgr-put-error">
        <TriangleAlert :size="13" />
        <span>{{ putError.message }}</span>
      </p>

      <div v-if="isMobile" class="srv-mgr-mobile">
        <ServerManagerMobileList
          v-if="mobilePane !== 'edit'"
          :drafts="drafts"
          :current-id="currentId"
          :mode="mobilePane === 'reorder' ? 'reorder' : 'list'"
          @select="openMobileEdit"
          @add="onAdd"
          @move="onMoveDraft"
          @reorder="onReorder"
        />

        <ServerEditForm
          v-else
          :draft="selected"
          :testing="isTesting"
          :result="selectedResult"
          @edit="onDraftEdited"
          @test="onTest"
          @request-delete="onRequestDelete"
        />
      </div>

      <div v-else class="srv-mgr-body">
        <ServerManagerList
          :drafts="drafts"
          :selected-id="selectedId"
          :current-id="currentId"
          :is-mobile="isMobile"
          @select="selectedId = $event"
          @add="onAdd"
          @move="onMove"
          @reorder="onReorder"
        />

        <ServerEditForm
          :draft="selected"
          :testing="isTesting"
          :result="selectedResult"
          @edit="onDraftEdited"
          @test="onTest"
          @request-delete="onRequestDelete"
        />
      </div>
    </div>

    <template #footer>
      <template v-if="isMobile && mobilePane === 'edit'">
        <button class="dialog-btn" :disabled="saving" @click="backToMobileList">
          {{ t('server.back') }}
        </button>
      </template>
      <template v-else>
        <button class="dialog-btn" :disabled="saving" @click="requestClose">
          {{ t('server.cancel') }}
        </button>
      </template>
      <button class="dialog-btn dialog-btn--primary" :disabled="!canSave" @click="onSave">
        <span v-if="saving" class="srv-mgr-spin" />
        {{ t('server.save') }}
      </button>
    </template>
  </BaseDialog>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useToast } from 'vue-toastification'
import { ArrowLeft, ArrowUpDown, TriangleAlert } from 'lucide-vue-next'
import BaseDialog from '../ui/BaseDialog.vue'
import ServerEditForm from './ServerEditForm.vue'
import ServerManagerList from './ServerManagerList.vue'
import ServerManagerMobileList from './ServerManagerMobileList.vue'
import { useI18n } from '../../composables/settings/useI18n'
import { uiConfirm } from '../../composables/ui/useConfirm'
import { useIsMobile } from '../../composables/ui/useIsMobile'
import { useMobileKeyboardInset } from '../../composables/keyboard/useMobileKeyboardInset'
import { LOCAL_SERVER_ID, activeServerId, switchServer } from '../../composables/remote/activeServer'
import { useRemoteServers } from '../../composables/remote/useRemoteServers'
import {
  closeServerManager,
  draftFromEntry,
  managerOpen,
  newDraft,
  omitKey,
  probeRemoteServer,
  putRemoteServers,
  serializeDraft,
  type ProbeRequest,
  type ProbeResult,
  type RemoteServerDraft,
} from '../../composables/remote/useRemoteServerAdmin'

const { t } = useI18n()
const toast = useToast()
const { isMobile } = useIsMobile()
const { servers, currentId, refreshRemoteServers } = useRemoteServers()

const drafts = ref<RemoteServerDraft[]>([])
const selectedId = ref<string | null>(null)
/** The saved state, so "are there unsaved edits" is a comparison rather than a
 *  flag every mutation has to remember to set. */
const baseline = ref('')
const busyOps = ref<Set<string>>(new Set())
const results = ref<Record<string, ProbeResult>>({})
const putError = ref<{ message: string; serverId: string | null } | null>(null)

// On a phone the manager is two pages inside one sheet: the roster, then the
// editor for one row. A single split view leaves neither half enough room once
// the soft keyboard is up.
type MobilePane = 'list' | 'edit' | 'reorder'
const mobilePane = ref<MobilePane>('list')
let editBaseline: RemoteServerDraft | null = null
let editWasNew = false

const dialogTitle = computed(() => {
  if (!isMobile.value) return t('server.managerTitle')
  if (mobilePane.value === 'edit') return t('server.editTitle')
  if (mobilePane.value === 'reorder') return t('server.reorderTitle')
  return t('server.managerTitle')
})

const selected = computed(() => drafts.value.find((d) => d.id === selectedId.value) ?? null)
const selectedResult = computed(() =>
  selectedId.value ? (results.value[selectedId.value] ?? null) : null
)
const isTesting = computed(() => selectedId.value !== null && hasBusy(testKey(selectedId.value)))
const saving = computed(() => hasBusy(SAVE_KEY))

const canSave = computed(
  () => drafts.value.length === 0 || drafts.value.every((d) => d.url.trim() !== '')
)

const snapshot = () => JSON.stringify(drafts.value.map(serializeDraft))
const isDirty = computed(() => snapshot() !== baseline.value)

function hasBusy(key: string): boolean {
  return busyOps.value.has(key)
}

function setBusy(key: string, busy: boolean) {
  const next = new Set(busyOps.value)
  if (busy) next.add(key)
  else next.delete(key)
  busyOps.value = next
}

const testKey = (id: string) => `test:${id}`
const SAVE_KEY = 'save'

// ── Soft keyboard ───────────────────────────────────────────────
//
// The sheet is lifted by the visual-viewport inset while a text field owns
// focus; the listener lifecycle lives in the composable.

const { inset: kbInset, reset: resetKeyboardInset } = useMobileKeyboardInset()
const dialogStyle = computed(() =>
  isMobile.value ? { '--srv-kb-inset': `${kbInset.value}px` } : undefined
)

// ── Loading ─────────────────────────────────────────────────────
//
// Drafts are rebuilt from the shared roster every time the dialog opens. The
// roster carries `has_token` but never a token, so a draft starts with nothing
// typed - which is exactly the state `serializeDraft` reads as "keep".

watch(
  managerOpen,
  (open) => {
    if (!open) return
    putError.value = null
    results.value = {}
    busyOps.value = new Set()
    drafts.value = servers.value.filter((s) => !s.local).map(draftFromEntry)
    selectedId.value = drafts.value[0]?.id ?? null
    mobilePane.value = 'list'
    editBaseline = null
    editWasNew = false
    resetKeyboardInset()
    baseline.value = snapshot()
    // Pick up a roster change made on another device while we were closed. The
    // drafts above are a one-time copy, so the re-read that lands afterwards
    // cannot clobber anything the user has typed since.
    void refreshRemoteServers()
  },
  { immediate: true }
)

// ── Editing ─────────────────────────────────────────────────────

function onAdd() {
  const draft = newDraft()
  drafts.value = [...drafts.value, draft]
  selectedId.value = draft.id
  if (isMobile.value) {
    mobilePane.value = 'edit'
    editBaseline = { ...draft }
    editWasNew = true
  }
}

function openMobileEdit(id: string) {
  const draft = drafts.value.find((d) => d.id === id)
  selectedId.value = id
  editBaseline = draft ? { ...draft } : null
  editWasNew = false
  mobilePane.value = 'edit'
}

/**
 * Leaving the editor. Unsaved edits to *this* row are rolled back rather than
 * carried silently into the list, and a brand-new row is dropped even when it
 * was not touched - an empty row would otherwise block Save forever.
 */
async function backToMobileList() {
  if (!isMobile.value || mobilePane.value !== 'edit') {
    mobilePane.value = 'list'
    return
  }

  const draft = selected.value
  const changed =
    !!draft && !!editBaseline && JSON.stringify(draft) !== JSON.stringify(editBaseline)
  if (changed) {
    const ok = await uiConfirm(t('server.discardChanges'), {
      title: t('server.editTitle'),
      confirmText: t('server.discard'),
      cancelText: t('server.cancel'),
      danger: true,
    })
    if (!ok) return
  }

  if (draft && (editWasNew || changed)) {
    if (editWasNew) {
      drafts.value = drafts.value.filter((d) => d.id !== draft.id)
      selectedId.value = drafts.value[0]?.id ?? null
    } else if (editBaseline) {
      Object.assign(draft, editBaseline)
    }
    results.value = omitKey(results.value, draft.id)
  }

  mobilePane.value = 'list'
  editBaseline = null
  editWasNew = false
}

function onReorder(fromId: string, toId: string, position: 'top' | 'bottom') {
  const from = drafts.value.findIndex((d) => d.id === fromId)
  const to = drafts.value.findIndex((d) => d.id === toId)
  if (from < 0 || to < 0 || from === to) return

  const next = [...drafts.value]
  const [moved] = next.splice(from, 1)
  // The target index shifts left once the dragged row is removed.
  const target = next.findIndex((d) => d.id === toId)
  next.splice(position === 'top' ? target : target + 1, 0, moved)
  drafts.value = next
}

function onMove(delta: number) {
  const from = drafts.value.findIndex((d) => d.id === selectedId.value)
  const to = from + delta
  if (from < 0 || to < 0 || to >= drafts.value.length) return
  const next = [...drafts.value]
  ;[next[from], next[to]] = [next[to], next[from]]
  drafts.value = next
}

/** The mobile reorder rows move themselves, so they name the row explicitly. */
function onMoveDraft(id: string, delta: number) {
  const from = drafts.value.findIndex((d) => d.id === id)
  const to = from + delta
  if (from < 0 || to < 0 || to >= drafts.value.length) return
  const next = [...drafts.value]
  ;[next[from], next[to]] = [next[to], next[from]]
  drafts.value = next
}

/** Any edit invalidates the last probe: the result describes a url/token pair
 *  that no longer exists. */
function onDraftEdited() {
  if (!selectedId.value) return
  results.value = omitKey(results.value, selectedId.value)
}

async function onRequestDelete() {
  const draft = selected.value
  if (!draft) return
  // Pulling the row we are *on* out from under ourselves would leave
  // `relayPrefix()` pointing at `/__srv/<gone>`. The save already switches back
  // to local first, but say so here rather than surprising the user later.
  const inUse = draft.id === activeServerId()
  const ok = await uiConfirm(
    t(inUse ? 'server.confirmDeleteActive' : 'server.confirmDelete', {
      name: draft.name || draft.url || draft.id,
    }),
    {
      title: t('server.delete'),
      confirmText: t('server.delete'),
      cancelText: t('server.cancel'),
      danger: true,
    }
  )
  if (!ok) return

  drafts.value = drafts.value.filter((d) => d.id !== draft.id)
  selectedId.value = drafts.value[0]?.id ?? null
  if (isMobile.value) {
    mobilePane.value = 'list'
    editBaseline = null
    editWasNew = false
  }
}

// ── Test connection ─────────────────────────────────────────────

function storedUrl(id: string): string | undefined {
  return servers.value.find((s) => s.id === id)?.url
}

/**
 * Which probe form to use.
 *
 * The by-id form makes the hub use *its* stored url and token, so it is only
 * valid while the row still describes the stored entry. Change the address and
 * the hub would probe the old host and report on a server the user is no longer
 * looking at - so anything touched falls back to sending the form's own values.
 */
function probeRequestFor(draft: RemoteServerDraft): ProbeRequest {
  const stored = storedUrl(draft.id)
  const untouched =
    stored !== undefined && draft.url.trim() === stored && !draft.tokenDirty && !draft.tokenCleared
  if (untouched) return { kind: 'entry', id: draft.id }
  return {
    kind: 'draft',
    url: draft.url.trim(),
    token: draft.tokenDirty && draft.tokenInput ? draft.tokenInput : undefined,
  }
}

async function onTest() {
  const draft = selected.value
  if (!draft) return
  const key = testKey(draft.id)
  if (hasBusy(key)) return
  setBusy(key, true)
  onDraftEdited()
  try {
    const result = await probeRemoteServer(probeRequestFor(draft))
    // A switch to another row while the probe was in flight must not paint its
    // answer onto that row's form.
    results.value = { ...results.value, [draft.id]: result }
  } finally {
    setBusy(key, false)
  }
}

// ── Saving ──────────────────────────────────────────────────────

async function onSave() {
  if (!canSave.value || saving.value) return
  putError.value = null
  setBusy(SAVE_KEY, true)
  try {
    // Removing the server we are on leaves the relay prefix pointing at an id
    // no server answers to, so step back to local *before* the roster loses it.
    // Checked against the submitted list rather than against "what was
    // deleted", which also repairs a roster that already lost the active id
    // some other way.
    const active = activeServerId()
    if (active !== LOCAL_SERVER_ID && !drafts.value.some((d) => d.id === active)) {
      const switched = await switchServer(LOCAL_SERVER_ID)
      if (!switched.ok) {
        putError.value = { message: t('server.switchFailed'), serverId: null }
        return
      }
    }

    const result = await putRemoteServers(drafts.value)
    if (!result.ok) {
      putError.value = { message: result.error, serverId: result.serverId }
      // Point at the row the hub rejected, so the message and the field it is
      // about are on screen together.
      if (result.serverId) {
        selectedId.value = result.serverId
        // The mobile list has no form beside it; bring the rejected row's
        // fields on screen with the message.
        if (isMobile.value) mobilePane.value = 'edit'
      }
      return
    }

    baseline.value = snapshot()
    if (result.refreshed) toast.success(t('server.saved'))
    else toast.warning(t('server.savedRefreshFailed'))

    // Saving from the phone's editor returns to the roster, so another row can
    // be edited without reopening the sheet. The roster's own Save (and the
    // desktop dialog) still close.
    if (isMobile.value && mobilePane.value === 'edit') {
      mobilePane.value = 'list'
      editBaseline = null
      editWasNew = false
      return
    }
    closeServerManager()
  } finally {
    setBusy(SAVE_KEY, false)
  }
}

async function requestClose() {
  if (isDirty.value) {
    const ok = await uiConfirm(t('server.closeUnsaved'), {
      title: t('server.managerTitle'),
      confirmText: t('server.discard'),
      cancelText: t('server.cancel'),
      danger: true,
    })
    if (!ok) return
  }
  closeServerManager()
}
</script>

<style src="./ServerManagerDialog.css"></style>
