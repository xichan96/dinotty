// F4 removed the `unwrap_used`/`expect_used` exemption for this module tree.
// `result_large_err` is a separate concern: the helpers here intentionally use
// `Response` as their error type, and boxing it is an API-wide change tracked
// outside F4, so the lint stays scoped to this module.
#![allow(clippy::result_large_err)]

mod git;
mod git_changes;
mod handlers;
mod mutations;
mod preview_ws;
mod remote;
mod router;
mod search;
mod syntax;
mod types;
mod upload;
pub(crate) mod util;
mod viewer;

pub use router::router;

pub use git::{
    workspace_git_diff, workspace_git_revert_lines, workspace_git_stage_lines,
    workspace_git_status, GitChange, GitDiffResponse, GitFileStatus, GitRevertBody, GitStageBody,
    GitStatusResponse,
};
pub use git_changes::{
    workspace_git_changes, workspace_git_file_diff, GitFileDiffQuery, WorkspaceChangeFile,
    WorkspaceChangesResponse, WorkspaceChangesSummary, WorkspaceGitFileDiffResponse,
};
pub use syntax::{workspace_syntax_check, SyntaxCheckBody, SyntaxCheckResponse, SyntaxDiagnostic};

pub use handlers::{
    reveal_in_file_manager, workspace_create_entry, workspace_cwd, workspace_delete,
    workspace_list, workspace_meta, workspace_move, workspace_preview_token, workspace_put_file,
    workspace_raw, workspace_rename, workspace_resolve, workspace_resolve_abs, workspace_reveal,
    workspace_search,
};
pub use preview_ws::serve_preview_asset;
pub(crate) use types::WorkspaceUploadResponse;
pub use types::{
    CreateEntryBody, CreateEntryQuery, DirEntry, ListResponse, MetaResponse, MoveBody,
    OkRelResponse, PanePathQuery, PaneQuery, PreviewTokenBody, PreviewTokenResponse, PutFileBody,
    RelResponse, RenameBody, ResolveAbsResponse, ResolveQuery, ResolveResponse, SearchMatch,
    SearchResponse, UploadQuery, WorkspaceCwdResponse, WorkspaceListQuery, WorkspaceSearchBody,
};
pub use upload::{
    uploads_adopt, uploads_clear, uploads_default_dir, uploads_status, workspace_upload,
    workspace_uploads,
};
pub use viewer::{
    check_viewer_access, open_viewer_handler, present_file_viewer, resolve_viewer_target,
    ViewerDelivery, ViewerError, ViewerTarget,
};

// Re-export helpers that `remote.rs` consumes via `crate::workspace::{...}`
// and that `git.rs` consumes via `super::{...}`. Visibility is `pub(crate)`
// (visible to the whole crate, including `src/` which is workspace's parent)
// matching the original `pub(super)` semantics of the un-split module.
pub(crate) use util::{
    detect_language, get_root, media_kind, normalize_join, office_kind, resolve_user_path,
    skip_text_preview, truncate_utf8_prefix, try_res, validate_entry_name, ws_err, MAX_DOWNLOAD,
    MAX_TEXT_PREVIEW,
};

// Re-export helpers that `tests.rs` consumes via `use super::*`. Gated on
// `#[cfg(test)]` since the non-test lib build has no other consumer and would
// otherwise flag these as unused imports.
#[cfg(test)]
pub(crate) use upload::{
    prepare_upload_base, suffixed_upload_name, upload_cap_label_bytes, upload_io_err,
    INSUFFICIENT_STORAGE,
};
#[cfg(test)]
pub(crate) use util::{byte_offset_to_column, is_user_path, parse_rg_json, path_must_be_under};

#[cfg(test)]
mod tests;

#[cfg(test)]
mod viewer_tests;
