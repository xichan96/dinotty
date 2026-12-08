// Viewer selection for a file preview, derived from the path and the server's
// meta kind. Pure so the template branch rules are testable without mounting.
import { isCsvPreviewFile } from './csvPreview'
import { isIpynbFile } from './ipynb'
import { structuredFormatForPath, type StructuredFormat } from './structuredOutline'

export interface FilePreviewKind {
  path: string
  isCsv: boolean
  isSvg: boolean
  isLog: boolean
  isIpynb: boolean
  structuredFormat: StructuredFormat | null
}

export function filePreviewKind(
  filePath: string | undefined,
  selectedRel: string | null | undefined,
  metaKind: string | null | undefined
): FilePreviewKind {
  const path = filePath || selectedRel || ''
  const lower = path.toLowerCase()
  const isCsv = isCsvPreviewFile(path)
  const isLog = lower.endsWith('.log')
  const isIpynb = isIpynbFile(path)
  const structuredFormat =
    metaKind === 'text' && !isIpynb && !isLog && !isCsv ? structuredFormatForPath(path) : null
  return {
    path,
    isCsv,
    isSvg: lower.endsWith('.svg'),
    isLog,
    isIpynb,
    structuredFormat,
  }
}
