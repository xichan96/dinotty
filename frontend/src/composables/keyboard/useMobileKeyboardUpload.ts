// Phone file upload and clipboard paste for the mobile keyboard.
import { ref, type Ref } from 'vue'
import { formatMB, type UploadProgress } from '../workspace/useUpload'
import type { UploadResponse } from '../../types/uploads'
import { shellEscapePath } from '../../utils/shell'
import { resolveResponsiveToastPosition } from '../../utils/toastPosition'

export interface MobileKeyboardUploadDeps {
  t: (key: string) => string
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  toast: any
  uploadFiles: (
    files: File[],
    options: { onProgress: (progress: UploadProgress) => void }
  ) => Promise<UploadResponse>
  uploadErrorStatus: (error: unknown) => number | undefined
  insertTextAtCaret: (text: string) => void
  emitUploadStatus: (data: UploadResponse) => void
  pasteSupported: Ref<boolean>
}

export function useMobileKeyboardUpload(deps: MobileKeyboardUploadDeps) {
  const phoneFileInputRef = ref<HTMLInputElement>()
  const phoneUploading = ref(false)
  const phoneUploadProgress = ref(0)
  const phoneUploadLoaded = ref(0)
  const phoneUploadTotal = ref(0)
  const phoneUploadProcessing = ref(false)

  function openPhoneFilePicker() {
    if (!phoneUploading.value) phoneFileInputRef.value?.click()
  }

  function phoneUploadProgressLabel() {
    if (phoneUploadProcessing.value) return deps.t('settings.uploads.processing')
    return `${formatMB(phoneUploadLoaded.value)} / ${formatMB(phoneUploadTotal.value)} MB`
  }

  function updatePhoneUploadProgress(p: UploadProgress) {
    phoneUploadLoaded.value = p.loaded
    phoneUploadTotal.value = p.total
    const pct = Math.max(0, Math.min(100, Math.round((p.loaded / p.total) * 100)))
    phoneUploadProgress.value = pct
    phoneUploadProcessing.value = pct >= 100
  }

  function uploadErrorMessage(err: unknown) {
    const status = deps.uploadErrorStatus(err)
    if (status === 413) return deps.t('mobileKb.uploadTooLarge')
    if (status === 507) return deps.t('settings.uploads.toastDiskFull')
    return deps.t('mobileKb.uploadFailed')
  }

  async function onPhoneFileInputChange(ev: Event) {
    const input = ev.target as HTMLInputElement
    const files = Array.from(input.files ?? [])
    input.value = ''
    if (!files.length || phoneUploading.value) return

    phoneUploading.value = true
    phoneUploadProgress.value = 0
    phoneUploadLoaded.value = 0
    phoneUploadTotal.value = 0
    phoneUploadProcessing.value = false
    try {
      const data = await deps.uploadFiles(files, { onProgress: updatePhoneUploadProgress })
      const paths = data.saved ?? []
      if (paths.length) deps.insertTextAtCaret(paths.map(shellEscapePath).join(' '))
      deps.emitUploadStatus(data)
      deps.toast.success(deps.t('mobileKb.uploadDone'), {
        position: resolveResponsiveToastPosition(),
      })
    } catch (err) {
      deps.toast.error(uploadErrorMessage(err), { position: resolveResponsiveToastPosition() })
    } finally {
      phoneUploading.value = false
      phoneUploadProgress.value = 0
      phoneUploadLoaded.value = 0
      phoneUploadTotal.value = 0
      phoneUploadProcessing.value = false
      input.value = ''
    }
  }

  async function onPhonePaste() {
    if (!deps.pasteSupported.value) return
    try {
      const text = await navigator.clipboard.readText()
      if (text) deps.insertTextAtCaret(text)
    } catch {
      // clipboard read may be denied
    }
  }

  return {
    phoneFileInputRef,
    phoneUploading,
    phoneUploadProgress,
    phoneUploadProgressLabel,
    openPhoneFilePicker,
    onPhoneFileInputChange,
    onPhonePaste,
  }
}
