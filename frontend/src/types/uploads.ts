export type {
  UploadDefaultDirResponse,
  UploadDirStatus,
  UploadOpResponse as UploadResponse,
} from './generated'

/** What `uploadFilesOneByOne` reports: one line per file, not the server's
 *  full status object. */
export interface UploadBatchResult {
  saved: string[]
  errors?: string[]
}
