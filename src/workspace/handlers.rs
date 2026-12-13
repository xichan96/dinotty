use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::{
    body::Body,
    extract::{Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};

use crate::platform::process::CommandNoWindowExt;
use crate::session::SessionManager;
use crate::workspace_mgmt::is_sensitive;

use super::remote;
use super::search::NativeSearchRequest;
use super::types::{
    CreateEntryBody, CreateEntryQuery, DirEntry, ListResponse, MetaResponse, MoveBody,
    OkRelResponse, PanePathQuery, PaneQuery, PreviewTokenBody, PreviewTokenResponse, PutFileBody,
    RelResponse, RenameBody, ResolveAbsResponse, ResolveQuery, ResolveResponse, SearchResponse,
    WorkspaceCwdResponse, WorkspaceListQuery, WorkspaceSearchBody,
};
use super::util::{
    detect_language, get_root, is_user_path, media_kind, normalize_join, office_kind,
    parent_dir_must_be_in_workspace, parse_rg_json, path_must_be_under, rel_from_root,
    resolve_byte_range, resolve_user_path, skip_text_preview, sort_dir_entries, ssh_session,
    truncate_utf8_prefix, try_res, ws_err, ByteRangeResult, MAX_DOWNLOAD, MAX_TEXT_PREVIEW,
};

#[allow(clippy::unused_async)]
pub async fn workspace_resolve(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<ResolveQuery>,
) -> impl IntoResponse {
    if let Some(session) = ssh_session(&manager, &q.pane_id) {
        return remote::remote_resolve(session, q.path).await;
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let joined = if is_user_path(&q.path) {
        resolve_user_path(dirs::home_dir(), &q.path)
    } else {
        try_res!(normalize_join(&root, &q.path))
    };
    let canon = joined
        .canonicalize()
        .map_err(|_| ws_err(StatusCode::NOT_FOUND, "path_not_found", "path not found"));
    let canon = try_res!(canon);
    try_res!(path_must_be_under(&root, &canon));
    let Some(rel) = rel_from_root(&root, &canon) else {
        return ws_err(StatusCode::BAD_REQUEST, "invalid_path", "bad path");
    };
    Json(ResolveResponse { rel }).into_response()
}

/// Resolves a terminal-emitted path to its absolute on-host form without the
/// workspace-root restriction of [`workspace_resolve`]. Terminal output names
/// paths anywhere on the machine (`/etc/hosts`, `~/...`), and the desktop
/// client's "reveal in file manager" action needs the local absolute path.
/// Returns the path string only — no content is read, so this is not a
/// workspace escape for reading data the session user could not already
/// reach from the terminal.
#[allow(clippy::unused_async)]
pub async fn workspace_resolve_abs(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<ResolveQuery>,
) -> Response {
    if ssh_session(&manager, &q.pane_id).is_some() {
        return ws_err(
            StatusCode::BAD_REQUEST,
            "unsupported_for_ssh",
            "not supported for SSH sessions",
        );
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let joined = if is_user_path(&q.path) {
        resolve_user_path(dirs::home_dir(), &q.path)
    } else {
        try_res!(normalize_join(&root, &q.path))
    };
    let canon = joined
        .canonicalize()
        .map_err(|_| ws_err(StatusCode::NOT_FOUND, "path_not_found", "path not found"));
    let canon = try_res!(canon);
    let abs = dunce::simplified(&canon);
    Json(ResolveAbsResponse { abs: abs.to_string_lossy().into_owned() }).into_response()
}

pub async fn workspace_list(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<WorkspaceListQuery>,
) -> Response {
    if let Some(session) = ssh_session(&manager, &q.pane_id) {
        return remote::remote_list(session, q.clone()).await;
    }
    // The directory scan (read_dir + per-entry canonicalize/metadata) is
    // blocking syscall I/O; run it on the blocking pool so a slow filesystem
    // (e.g. a mounted NAS volume) cannot stall a tokio worker thread.
    tokio::task::spawn_blocking(move || list_dirs_blocking(&manager, &q)).await.unwrap_or_else(
        |_| ws_err(StatusCode::INTERNAL_SERVER_ERROR, "listing_failed", "listing task panicked"),
    )
}

fn list_dirs_blocking(manager: &SessionManager, q: &WorkspaceListQuery) -> Response {
    let outside_pane_jail = q.free || q.root.as_deref() == Some("/");
    let (raw_target, target, cwd_display) = if q.free {
        let trimmed = q.path.trim();
        let requested = if trimmed == "~" {
            dirs::home_dir().unwrap_or_default()
        } else {
            PathBuf::from(trimmed)
        };
        if !requested.is_absolute() {
            return ws_err(StatusCode::BAD_REQUEST, "path_not_absolute", "path must be absolute");
        }
        let raw = requested.clone();
        let Ok(target) = requested.canonicalize() else {
            return ws_err(StatusCode::NOT_FOUND, "path_not_found", "not found");
        };
        let cwd = dunce::simplified(&target).to_string_lossy().into_owned();
        (raw, target, cwd)
    } else {
        let root = match q.root.as_deref() {
            Some("/") => PathBuf::from("/"),
            Some("~") => dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")),
            _ => try_res!(get_root(manager, &q.pane_id)),
        };
        let raw_target = try_res!(normalize_join(&root, &q.path));
        if !raw_target.exists() {
            return ws_err(StatusCode::NOT_FOUND, "path_not_found", "not found");
        }
        try_res!(path_must_be_under(&root, &raw_target));
        let target = if outside_pane_jail {
            match raw_target.canonicalize() {
                Ok(p) => p,
                Err(_) => return ws_err(StatusCode::NOT_FOUND, "path_not_found", "not found"),
            }
        } else {
            raw_target.clone()
        };
        let cwd = dunce::simplified(&root).to_string_lossy().into_owned();
        (raw_target, target, cwd)
    };
    // Sensitivity: check the raw (pre-canonicalize) path AND the canonical path.
    // macOS canonicalize rewrites /etc -> /private/etc, so the raw form is the
    // only reliable catch for a directly-named system dir; the canonical form
    // catches a symlink resolving into a sensitive dir (mirrors
    // validate_workspace_path dual check).
    if outside_pane_jail && (is_sensitive(&raw_target) || is_sensitive(&target)) {
        return ws_err(StatusCode::FORBIDDEN, "sensitive_path", "sensitive system directory");
    }
    if !target.is_dir() {
        return ws_err(StatusCode::BAD_REQUEST, "not_a_directory", "not a directory");
    }
    let entries = match std::fs::read_dir(&target) {
        Ok(rd) => rd.filter_map(std::result::Result::ok).collect::<Vec<_>>(),
        Err(e) => {
            return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "listing_failed", e.to_string())
        }
    };
    let listed_dir = target.canonicalize().unwrap_or_else(|_| target.clone());
    let mut list = entries
        .into_iter()
        .filter_map(|e| {
            let raw_path = e.path();
            if outside_pane_jail {
                if is_sensitive(&raw_path) {
                    return None;
                }
                // Follow the link only for the sensitivity check. A broken
                // link has no canonical target and is still listed below.
                if let Ok(canonical) = raw_path.canonicalize() {
                    if is_sensitive(&canonical) {
                        return None;
                    }
                }
            }
            let (is_dir, size, is_symlink, is_cycle) = entry_flags(&raw_path, &listed_dir)?;
            Some(DirEntry {
                name: e.file_name().to_string_lossy().into_owned(),
                is_dir,
                size,
                is_symlink,
                is_cycle,
            })
        })
        .collect::<Vec<_>>();
    sort_dir_entries(&mut list);
    let path_display = q.path.trim().trim_start_matches('/').to_string();
    Json(ListResponse { cwd: cwd_display, path: path_display, entries: list }).into_response()
}

/// Type/size/cycle flags for one directory listing entry.
///
/// `is_dir` and `size` follow symlinks (they describe what opening the entry
/// would show). A symlink whose target is the listed directory itself or one
/// of its ancestors is a cycle: expanding it would re-list a directory already
/// on the path, so the frontend must not recurse into it.
///
/// Returns `None` for a non-symlink that vanished or cannot be stat'ed. Broken
/// and looping symlinks stay listed with `is_dir = false` instead of being
/// dropped or panicking.
fn entry_flags(entry_path: &Path, listed_dir: &Path) -> Option<(bool, u64, bool, bool)> {
    let is_symlink =
        std::fs::symlink_metadata(entry_path).is_ok_and(|m| m.file_type().is_symlink());
    let meta = std::fs::metadata(entry_path).ok();
    if meta.is_none() && !is_symlink {
        return None;
    }
    let mut is_dir = meta.as_ref().is_some_and(std::fs::Metadata::is_dir);
    let mut size = meta.as_ref().map_or(0, std::fs::Metadata::len);
    let mut is_cycle = false;
    if is_symlink && is_dir {
        if let Ok(target) = entry_path.canonicalize() {
            is_cycle = listed_dir.starts_with(&target);
        } else {
            // Link loop or an unresolvable target: keep the row visible but
            // never offer it as a directory the tree can descend into.
            is_dir = false;
            size = 0;
        }
    }
    Some((is_dir, size, is_symlink, is_cycle))
}

/// Cross-workspace text search via ripgrep.
///
/// Returns 502 if ripgrep is not on PATH (Windows users must install it manually).
pub async fn workspace_search(
    State(manager): State<Arc<SessionManager>>,
    Json(body): Json<WorkspaceSearchBody>,
) -> Response {
    if ssh_session(&manager, &body.pane_id).is_some() {
        return ws_err(
            StatusCode::BAD_REQUEST,
            "unsupported_for_ssh",
            "search not supported for SSH sessions",
        );
    }
    if Path::new(&body.path).is_absolute() {
        return ws_err(
            StatusCode::BAD_REQUEST,
            "path_not_relative",
            "path must be relative to workspace",
        );
    }
    let root = try_res!(get_root(&manager, &body.pane_id));
    let target = try_res!(normalize_join(&root, &body.path));
    try_res!(path_must_be_under(&root, &target));
    if !target.exists() {
        return ws_err(StatusCode::NOT_FOUND, "path_not_found", "path not found");
    }
    if !target.is_dir() {
        return ws_err(StatusCode::BAD_REQUEST, "not_a_directory", "not a directory");
    }
    let query = body.query.trim();
    if query.is_empty() {
        return Json(SearchResponse { matches: vec![], truncated: false }).into_response();
    }
    let max = body.max_results.unwrap_or(100).clamp(1, 500);

    let regex = body.regex.unwrap_or(false);
    let word = body.word.unwrap_or(true);
    let case_sensitive = body.case_sensitive.unwrap_or(true);

    let mut cmd = tokio::process::Command::new("rg");
    cmd.no_window();
    // The timeout below drops the child future; without this a large repo
    // search would keep running after the HTTP request has already failed.
    cmd.kill_on_drop(true);
    cmd.current_dir(&root);
    cmd.arg("--json");
    if !regex {
        cmd.arg("-F");
    }
    if word {
        cmd.arg("-w");
    }
    if !case_sensitive {
        cmd.arg("-i");
    }
    cmd.arg(query);
    cmd.arg(body.path.trim().trim_start_matches('/'));
    if let Some(ref pat) = body.file_pattern {
        cmd.args(["--glob", pat]);
    }
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());
    for key in crate::pty::claude_session_env_keys_to_strip() {
        cmd.env_remove(key);
    }

    let timeout_dur = std::time::Duration::from_secs(10);
    let output = match tokio::time::timeout(timeout_dur, cmd.output()).await {
        Ok(Ok(o)) => o,
        Ok(Err(e)) => {
            if e.kind() == ErrorKind::NotFound {
                return native_search_response(NativeSearchRequest {
                    root,
                    target,
                    query: query.to_string(),
                    file_pattern: body.file_pattern.clone(),
                    regex,
                    word,
                    case_sensitive,
                    max,
                })
                .await;
            }
            return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "search_failed", e.to_string());
        }
        Err(_) => return ws_err(StatusCode::GATEWAY_TIMEOUT, "search_timeout", "search timeout"),
    };

    // rg exits 1 when there are no matches and 2 on an error. Exit 2 can still
    // carry matches (e.g. one unreadable file alongside readable hits), so
    // only fail when stdout is empty too.
    if output.status.code() == Some(2) && output.stdout.is_empty() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return ws_err(StatusCode::BAD_REQUEST, "search_failed", detail.trim());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    // Ask for one extra row so "exactly max" and "truncated" are distinguishable.
    let mut matches = parse_rg_json(&stdout, max.saturating_add(1));
    let truncated = matches.len() > max;
    matches.truncate(max);
    Json(SearchResponse { matches, truncated }).into_response()
}

/// Search without ripgrep. The scan is blocking filesystem I/O, so it runs on
/// the blocking pool; the walker itself is bounded by file count, file size and
/// wall-clock time to keep a huge workspace from pinning a worker forever.
async fn native_search_response(request: NativeSearchRequest) -> Response {
    let result = tokio::task::spawn_blocking(move || request.run()).await;
    match result {
        Ok(Ok(result)) => {
            Json(SearchResponse { matches: result.matches, truncated: result.truncated })
                .into_response()
        }
        Ok(Err(detail)) => ws_err(StatusCode::BAD_REQUEST, "search_failed", &detail),
        Err(e) => ws_err(StatusCode::INTERNAL_SERVER_ERROR, "search_failed", e.to_string()),
    }
}

#[allow(clippy::unused_async)]
pub async fn workspace_meta(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<PanePathQuery>,
) -> impl IntoResponse {
    if let Some(session) = ssh_session(&manager, &q.pane_id) {
        return remote::remote_meta(session, q.clone()).await;
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let target = try_res!(normalize_join(&root, &q.path));
    if !target.is_file() {
        return ws_err(StatusCode::BAD_REQUEST, "not_a_file", "not a file");
    }
    try_res!(path_must_be_under(&root, &target));
    let meta = match std::fs::metadata(&target) {
        Ok(m) => m,
        Err(e) => return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "read_failed", e.to_string()),
    };
    if meta.len() > MAX_DOWNLOAD {
        return ws_err(StatusCode::BAD_REQUEST, "file_too_large", "file too large");
    }
    if let Some((kind, mime)) = media_kind(&target) {
        return Json(MetaResponse::media(kind, mime)).into_response();
    }
    if let Some((kind, mime)) = office_kind(&target) {
        return Json(MetaResponse::media(kind, mime)).into_response();
    }
    if skip_text_preview(&target) {
        return Json(MetaResponse::unsupported()).into_response();
    }
    let bytes = match std::fs::read(&target) {
        Ok(b) => b,
        Err(e) => return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "read_failed", e.to_string()),
    };
    let truncated = bytes.len() > MAX_TEXT_PREVIEW;
    let slice = truncate_utf8_prefix(&bytes, MAX_TEXT_PREVIEW);
    let text = match std::str::from_utf8(slice) {
        Ok(t) => t.to_string(),
        Err(_) => return Json(MetaResponse::unsupported()).into_response(),
    };
    let lang = detect_language(&target);
    let kind = if lang == "markdown" {
        "markdown"
    } else if lang == "html" {
        "html"
    } else {
        "text"
    };
    let canonical = dunce::canonicalize(&target).unwrap_or(target);
    Json(MetaResponse {
        kind,
        content: Some(text),
        language: Some(lang.into()),
        truncated,
        mime: None,
        message: truncated.then_some("truncated".into()),
        uri: crate::lsp::path_to_file_uri(dunce::simplified(&canonical)),
    })
    .into_response()
}

/// Mint the token the sandboxed HTML preview uses to read its own assets.
///
/// The frame cannot authenticate (opaque origin, no cookie), so the host page
/// asks for a capability and injects it as a `<base href>`. See
/// [`super::preview_ws`] for why the sandbox is not widened instead.
///
/// The capability covers the *parent* of the document's directory, and the
/// response returns the document's directory relative to it. A page in
/// `prototype/` that links `../assets/app.css` therefore stays inside the
/// token: the base is `/preview-ws/<token>/prototype/`, and `..` walks to
/// `/preview-ws/<token>/assets/app.css`. A document at the workspace root has
/// no parent to widen to, so its own directory is the scope.
///
/// Files above the document's own directory are served only when they carry a
/// static-asset extension; the document's own directory keeps its old reach.
/// See [`super::preview_ws`] for the boundary.
#[allow(clippy::unused_async)]
pub async fn workspace_preview_token(
    State(manager): State<Arc<SessionManager>>,
    Json(body): Json<PreviewTokenBody>,
) -> Response {
    if ssh_session(&manager, &body.pane_id).is_some() {
        return ws_err(
            StatusCode::BAD_REQUEST,
            "unsupported_for_ssh",
            "not supported for SSH sessions",
        );
    }
    let root = try_res!(get_root(&manager, &body.pane_id));
    let root = root.canonicalize().unwrap_or(root);
    let joined = try_res!(normalize_join(&root, &body.path));
    let dir = if joined.is_dir() {
        joined
    } else {
        joined.parent().map_or_else(|| joined.clone(), Path::to_path_buf)
    };
    let Ok(dir) = dir.canonicalize() else {
        return ws_err(StatusCode::NOT_FOUND, "path_not_found", "path not found");
    };
    try_res!(path_must_be_under(&root, &dir));
    if !dir.is_dir() {
        return ws_err(StatusCode::BAD_REQUEST, "not_a_directory", "not a directory");
    }
    // One level up is what `../assets/...` needs while keeping the token to a
    // single directory. At the workspace root there is no parent to use.
    let scope = if dir == root {
        root.clone()
    } else {
        dir.parent().map_or_else(|| root.clone(), Path::to_path_buf)
    };
    let scope = scope.canonicalize().unwrap_or(scope);
    try_res!(path_must_be_under(&root, &scope));
    let base_path = rel_from_root(&scope, &dir).unwrap_or_default();
    Json(PreviewTokenResponse { token: super::preview_ws::mint(&scope, &dir), base_path })
        .into_response()
}

pub async fn workspace_raw(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<PanePathQuery>,
    req_headers: HeaderMap,
) -> Response {
    if let Some(session) = ssh_session(&manager, &q.pane_id) {
        return remote::remote_raw(session, q.clone()).await;
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let target = try_res!(normalize_join(&root, &q.path));
    if !target.is_file() {
        return ws_err(StatusCode::BAD_REQUEST, "not_a_file", "not a file");
    }
    try_res!(path_must_be_under(&root, &target));
    let meta = match tokio::fs::metadata(&target).await {
        Ok(m) => m,
        Err(e) => return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "read_failed", e.to_string()),
    };
    if meta.len() > MAX_DOWNLOAD {
        return ws_err(StatusCode::BAD_REQUEST, "file_too_large", "file too large");
    }
    let len = meta.len();
    let mime = media_kind(&target).map_or_else(
        || mime_guess::from_path(&target).first_or_octet_stream().to_string(),
        |(_, m)| m.to_string(),
    );
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&mime)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));

    if len == 0 {
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from_static("0"));
        return (StatusCode::OK, headers, Body::empty()).into_response();
    }

    let range = req_headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map_or(ByteRangeResult::Full, |r| resolve_byte_range(r, len));

    match range {
        ByteRangeResult::Partial { start, end } => {
            use tokio::io::{AsyncReadExt, AsyncSeekExt};
            let mut file = match tokio::fs::File::open(&target).await {
                Ok(f) => f,
                Err(e) => {
                    return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "read_failed", e.to_string())
                }
            };
            #[allow(clippy::cast_possible_truncation)]
            let chunk_len = (end - start + 1) as usize;
            let mut chunk = vec![0u8; chunk_len];
            if let Err(e) = file.seek(std::io::SeekFrom::Start(start)).await {
                return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "read_failed", e.to_string());
            }
            if let Err(e) = file.read_exact(&mut chunk).await {
                return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "read_failed", e.to_string());
            }
            let cr = format!("bytes {start}-{end}/{len}");
            if let Ok(hv) = HeaderValue::from_str(&cr) {
                headers.insert(header::CONTENT_RANGE, hv);
            }
            headers.insert(
                header::CONTENT_LENGTH,
                HeaderValue::from_str(&chunk_len.to_string())
                    .unwrap_or_else(|_| HeaderValue::from_static("0")),
            );
            (StatusCode::PARTIAL_CONTENT, headers, Body::from(chunk)).into_response()
        }
        ByteRangeResult::NotSatisfiable => {
            let cr = format!("bytes */{len}");
            if let Ok(hv) = HeaderValue::from_str(&cr) {
                headers.insert(header::CONTENT_RANGE, hv);
            }
            (StatusCode::RANGE_NOT_SATISFIABLE, headers, Body::empty()).into_response()
        }
        ByteRangeResult::Full => {
            let file = match tokio::fs::File::open(&target).await {
                Ok(f) => f,
                Err(e) => {
                    return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "read_failed", e.to_string())
                }
            };
            let stream = tokio_util::io::ReaderStream::new(file);
            headers.insert(
                header::CONTENT_LENGTH,
                HeaderValue::from_str(&len.to_string())
                    .unwrap_or_else(|_| HeaderValue::from_static("0")),
            );
            (StatusCode::OK, headers, Body::from_stream(stream)).into_response()
        }
    }
}

#[allow(clippy::unused_async)]
pub async fn workspace_create_entry(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<CreateEntryQuery>,
    Json(body): Json<CreateEntryBody>,
) -> Response {
    if let Some(session) = ssh_session(&manager, &q.pane_id) {
        return remote::remote_create_entry(
            session,
            q.parent.clone(),
            body.kind.clone(),
            body.name.clone(),
            q.cwd.clone(),
        )
        .await;
    }
    let name = try_res!(super::util::validate_entry_name(&body.name));
    let kind = body.kind.to_lowercase();
    if kind != "file" && kind != "dir" {
        return ws_err(StatusCode::BAD_REQUEST, "invalid_kind", "invalid kind");
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let parent_dir = try_res!(normalize_join(&root, &q.parent));
    if !parent_dir.is_dir() {
        return ws_err(StatusCode::BAD_REQUEST, "not_a_directory", "parent not a directory");
    }
    try_res!(path_must_be_under(&root, &parent_dir));
    let dest = parent_dir.join(name);
    if dest.exists() {
        return ws_err(StatusCode::CONFLICT, "already_exists", "already exists");
    }
    if kind == "dir" {
        if let Err(e) = std::fs::create_dir(&dest) {
            return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "create_failed", e.to_string());
        }
    } else if let Err(e) = std::fs::OpenOptions::new().create_new(true).write(true).open(&dest) {
        return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "create_failed", e.to_string());
    }
    let Some(rel) = rel_from_root(&root, &dest) else {
        return ws_err(StatusCode::BAD_REQUEST, "invalid_path", "bad path");
    };
    Json(RelResponse { rel }).into_response()
}

#[allow(clippy::unused_async)]
pub async fn workspace_put_file(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<PanePathQuery>,
    Json(body): Json<PutFileBody>,
) -> Response {
    if let Some(session) = ssh_session(&manager, &q.pane_id) {
        return remote::remote_put_file(session, q.clone(), body.content.clone()).await;
    }
    if body.content.len() as u64 > MAX_DOWNLOAD {
        return ws_err(StatusCode::BAD_REQUEST, "content_too_large", "content too large");
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let target = try_res!(normalize_join(&root, &q.path));
    if target.exists() && target.is_dir() {
        return ws_err(StatusCode::BAD_REQUEST, "is_directory", "is directory");
    }
    try_res!(parent_dir_must_be_in_workspace(&root, &target));
    if let Err(e) = std::fs::write(&target, body.content.as_bytes()) {
        return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "write_failed", e.to_string());
    }
    Json(crate::api::types::OkResponse { ok: true }).into_response()
}

#[allow(clippy::unused_async)]
pub async fn workspace_reveal(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<PanePathQuery>,
) -> Response {
    if ssh_session(&manager, &q.pane_id).is_some() {
        return ws_err(
            StatusCode::BAD_REQUEST,
            "unsupported_for_ssh",
            "reveal not supported for SSH sessions",
        );
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let target = try_res!(normalize_join(&root, &q.path));
    if !target.exists() {
        return ws_err(StatusCode::NOT_FOUND, "path_not_found", "not found");
    }
    try_res!(path_must_be_under(&root, &target));
    let target = dunce::simplified(&target);
    if let Err(e) = reveal_in_file_manager(target) {
        return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "reveal_failed", e.to_string());
    }
    Json(crate::api::types::OkResponse { ok: true }).into_response()
}

/// Opens the OS file manager at `path`, selecting it where the platform's file
/// manager supports a selection argument.
///
/// Spawns are detached and never waited on. Public so the desktop shell can
/// reveal a downloaded installer without duplicating the per-OS command lines.
///
/// # Errors
///
/// Returns the spawn error when the platform's file manager cannot be started.
pub fn reveal_in_file_manager(path: &Path) -> std::io::Result<()> {
    reveal_command(path).spawn().map(|_| ())
}

#[cfg(target_os = "windows")]
fn reveal_command(path: &Path) -> std::process::Command {
    let mut command = std::process::Command::new("explorer.exe");
    command.no_window().arg(format!("/select,{}", path.display()));
    command
}

#[cfg(target_os = "macos")]
fn reveal_command(path: &Path) -> std::process::Command {
    let mut command = std::process::Command::new("open");
    command.no_window().arg("-R").arg(path);
    command
}

#[cfg(all(unix, not(target_os = "macos")))]
fn reveal_command(path: &Path) -> std::process::Command {
    let mut command = std::process::Command::new("xdg-open");
    // The Linux file managers these desktops ship have no select-one-file
    // argument, so open the containing directory instead.
    command.no_window().arg(path.parent().unwrap_or(path));
    command
}

#[allow(clippy::unused_async)]
pub async fn workspace_delete(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<PanePathQuery>,
) -> Response {
    if let Some(session) = ssh_session(&manager, &q.pane_id) {
        return remote::remote_delete(session, q.clone()).await;
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let target = try_res!(normalize_join(&root, &q.path));
    if !target.exists() {
        return ws_err(StatusCode::NOT_FOUND, "path_not_found", "not found");
    }
    try_res!(path_must_be_under(&root, &target));
    let Ok(root_canon) = root.canonicalize() else {
        return ws_err(StatusCode::NOT_FOUND, "cwd_unavailable", "cwd");
    };
    let Ok(cand_canon) = target.canonicalize() else {
        return ws_err(StatusCode::NOT_FOUND, "path_not_found", "not found");
    };
    if cand_canon == root_canon {
        return ws_err(
            StatusCode::BAD_REQUEST,
            "cannot_delete_root",
            "cannot delete workspace root",
        );
    }
    if target.is_file() {
        if let Err(e) = std::fs::remove_file(&target) {
            return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "delete_failed", e.to_string());
        }
    } else if target.is_dir() {
        if let Err(e) = std::fs::remove_dir_all(&target) {
            return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "delete_failed", e.to_string());
        }
    } else {
        return ws_err(
            StatusCode::BAD_REQUEST,
            "not_a_file_or_directory",
            "not a file or directory",
        );
    }
    Json(crate::api::types::OkResponse { ok: true }).into_response()
}

#[allow(clippy::unused_async)]
pub async fn workspace_rename(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<PanePathQuery>,
    Json(body): Json<RenameBody>,
) -> Response {
    if let Some(session) = ssh_session(&manager, &q.pane_id) {
        return remote::remote_rename(session, q.clone(), body.new_name.clone()).await;
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let target = try_res!(normalize_join(&root, &q.path));
    if !target.exists() {
        return ws_err(StatusCode::NOT_FOUND, "path_not_found", "not found");
    }
    try_res!(path_must_be_under(&root, &target));
    let new_name = match super::util::validate_entry_name(&body.new_name) {
        Ok(n) => n.to_owned(),
        Err(e) => return e,
    };
    let parent = match target.parent() {
        Some(p) => p.to_path_buf(),
        None => return ws_err(StatusCode::BAD_REQUEST, "invalid_path", "invalid path"),
    };
    let dest = parent.join(&new_name);
    if dest.exists() {
        return ws_err(StatusCode::CONFLICT, "already_exists", "already exists");
    }
    if let Err(e) = std::fs::rename(&target, &dest) {
        return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "rename_failed", e.to_string());
    }
    let rel = rel_from_root(&root, &dest).unwrap_or_default();
    Json(OkRelResponse { ok: true, rel }).into_response()
}

#[allow(clippy::unused_async)]
pub async fn workspace_move(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<PanePathQuery>,
    Json(body): Json<MoveBody>,
) -> Response {
    if let Some(session) = ssh_session(&manager, &q.pane_id) {
        return remote::remote_move(session, q.clone(), body.dest.clone()).await;
    }
    let root = try_res!(get_root(&manager, &q.pane_id));
    let source = try_res!(normalize_join(&root, &q.path));
    if !source.exists() {
        return ws_err(StatusCode::NOT_FOUND, "path_not_found", "source not found");
    }
    try_res!(path_must_be_under(&root, &source));
    let dest_dir = try_res!(normalize_join(&root, &body.dest));
    if !dest_dir.is_dir() {
        return ws_err(StatusCode::BAD_REQUEST, "not_a_directory", "dest is not a directory");
    }
    try_res!(path_must_be_under(&root, &dest_dir));
    let file_name = match source.file_name() {
        Some(n) => n.to_owned(),
        None => return ws_err(StatusCode::BAD_REQUEST, "invalid_path", "invalid source path"),
    };
    let dest = dest_dir.join(&file_name);
    if dest.exists() {
        return ws_err(StatusCode::CONFLICT, "already_exists", "already exists in destination");
    }
    if source.is_dir() {
        let dest_canon = dest_dir.canonicalize().unwrap_or_else(|_| dest_dir.clone());
        let source_canon = source.canonicalize().unwrap_or_else(|_| source.clone());
        if dest_canon.starts_with(&source_canon) {
            return ws_err(
                StatusCode::BAD_REQUEST,
                "cannot_move_into_itself",
                "cannot move into itself",
            );
        }
    }
    if let Err(e) = std::fs::rename(&source, &dest) {
        return ws_err(StatusCode::INTERNAL_SERVER_ERROR, "move_failed", e.to_string());
    }
    let rel = rel_from_root(&root, &dest).unwrap_or_default();
    Json(OkRelResponse { ok: true, rel }).into_response()
}

#[allow(clippy::unused_async)]
pub async fn workspace_cwd(
    State(manager): State<Arc<SessionManager>>,
    Query(q): Query<PaneQuery>,
) -> Response {
    let Some(session) = manager.session(&q.pane_id) else {
        return ws_err(StatusCode::NOT_FOUND, "pane_not_found", "unknown pane");
    };
    let Some(cwd) = session.cwd_for_workspace() else {
        return ws_err(StatusCode::CONFLICT, "cwd_unavailable", "cwd_unavailable_for_backend");
    };
    let cwd_path = dunce::simplified(&cwd);
    let cwd = cwd_path.to_string_lossy().into_owned();
    let uri = crate::lsp::path_to_file_uri(cwd_path);
    Json(WorkspaceCwdResponse { cwd, uri }).into_response()
}
