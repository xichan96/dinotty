use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use axum_extra::extract::Multipart;

use crate::platform::fs as platform_fs;

use super::helpers::{native_approval_response, plugin_err, require_native_approval};
use super::manager::PluginManagerState;
use super::types::{
    DeleteQuery, DevLinkRequest, InstallDirRequest, NativeApprovalQuery, PluginInfo,
    PluginManifest, PluginStateValue,
};
use crate::context::PluginSettingsCtx;

#[allow(clippy::unused_async)]
pub async fn list_plugins(State(pm): State<PluginManagerState>) -> Json<Vec<PluginInfo>> {
    Json(pm.list())
}

/// # Errors
/// Returns `StatusCode::NOT_FOUND` if the plugin is not found.
#[allow(clippy::unused_async)]
pub async fn plugin_detail(
    Path(id): Path<String>,
    State(pm): State<PluginManagerState>,
) -> Result<Json<PluginInfo>, StatusCode> {
    pm.registry.get(&id).map(|info| Json(info.clone())).ok_or(StatusCode::NOT_FOUND)
}

/// # Panics
/// Panics if the response builder fails (all status codes and headers are static, so this should not happen).
#[expect(
    clippy::expect_used,
    reason = "status, headers and body are all statically known to be valid"
)]
pub async fn plugin_asset(
    Path((id, subpath)): Path<(String, String)>,
    State(pm): State<PluginManagerState>,
) -> Response {
    if subpath.contains("..") {
        return plugin_err(StatusCode::BAD_REQUEST, "invalid_path", "invalid path");
    }

    let plugin_path = pm.plugin_dir.join(&id);
    let file_path = plugin_path.join(&subpath);

    let Ok(canonical) = std::fs::canonicalize(&file_path) else {
        return plugin_err(StatusCode::NOT_FOUND, "file_not_found", "file not found");
    };
    let Ok(canonical_plugin) = std::fs::canonicalize(&plugin_path) else {
        return plugin_err(StatusCode::NOT_FOUND, "plugin_not_found", "plugin not found");
    };
    if !canonical.starts_with(&canonical_plugin) {
        return plugin_err(StatusCode::FORBIDDEN, "access_denied", "access denied");
    }

    let Ok(content) = tokio::fs::read(&file_path).await else {
        return plugin_err(StatusCode::NOT_FOUND, "file_not_found", "file not found");
    };
    let mime = mime_guess::from_path(&file_path).first_or_octet_stream();

    let is_dev_link = pm.registry.get(&id).is_some_and(|info| info.is_dev_link);
    let cache_control = if is_dev_link { "no-cache" } else { "private, max-age=3600" };

    Response::builder()
        .header("Content-Type", mime.as_ref())
        .header("Cache-Control", cache_control)
        .header("X-Content-Type-Options", "nosniff")
        .body(Body::from(content))
        .expect("static headers and body are always valid")
}

pub async fn install_plugin(
    State(pm): State<PluginManagerState>,
    Query(query): Query<NativeApprovalQuery>,
    mut multipart: Multipart,
) -> Response {
    let field = match multipart.next_field().await {
        Ok(Some(f)) => f,
        Ok(None) => return plugin_err(StatusCode::BAD_REQUEST, "no_file", "no file"),
        Err(e) => return plugin_err(StatusCode::BAD_REQUEST, "install_failed", &e.to_string()),
    };
    let data = match field.bytes().await {
        Ok(d) => d,
        Err(e) => return plugin_err(StatusCode::BAD_REQUEST, "install_failed", &e.to_string()),
    };

    match pm.install_with_approval(&data, query.approve_native).await {
        Ok(manifest) => Json(manifest).into_response(),
        Err(e) => native_approval_response(&e)
            .unwrap_or_else(|| plugin_err(StatusCode::INTERNAL_SERVER_ERROR, "install_failed", &e)),
    }
}

pub async fn update_plugin(
    Path(id): Path<String>,
    State(pm): State<PluginManagerState>,
    Query(query): Query<NativeApprovalQuery>,
    mut multipart: Multipart,
) -> Response {
    let field = match multipart.next_field().await {
        Ok(Some(f)) => f,
        Ok(None) => return plugin_err(StatusCode::BAD_REQUEST, "no_file", "no file"),
        Err(e) => return plugin_err(StatusCode::BAD_REQUEST, "update_failed", &e.to_string()),
    };
    let data = match field.bytes().await {
        Ok(d) => d,
        Err(e) => return plugin_err(StatusCode::BAD_REQUEST, "update_failed", &e.to_string()),
    };

    match pm.update_with_approval(&id, &data, query.approve_native).await {
        Ok(manifest) => Json(manifest).into_response(),
        Err(e) => native_approval_response(&e)
            .unwrap_or_else(|| plugin_err(StatusCode::INTERNAL_SERVER_ERROR, "update_failed", &e)),
    }
}

pub async fn delete_plugin(
    Path(id): Path<String>,
    Query(query): Query<DeleteQuery>,
    State(PluginSettingsCtx { plugins: pm, settings, subscriptions }): State<PluginSettingsCtx>,
) -> Response {
    // Guard: refuse to uninstall a plugin that currently subscribes to
    // `auth.verification_code` while `login_method=verification_code`. Removing
    // the only notifier would silently lock the user out of remote login.
    let login_method = {
        let s = settings.read().await;
        s.auth.login_method.clone()
    };
    if login_method == "verification_code"
        && subscriptions.has_subscriber_in(&id, "auth.verification_code")
    {
        return plugin_err(
            StatusCode::CONFLICT,
            "update_failed",
            "当前登录方式为验证码，卸载此插件将导致远程无法登录。请先在设置中切回令牌登录",
        );
    }

    match pm.delete(&id, query.keep_data).await {
        Ok(()) => {
            // Best-effort cleanup of subscription state so reinstall starts fresh.
            subscriptions.unsubscribe_all(&id);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => plugin_err(StatusCode::INTERNAL_SERVER_ERROR, "delete_failed", &e),
    }
}

#[allow(clippy::unused_async)]
pub async fn dev_link_plugin(
    State(pm): State<PluginManagerState>,
    Json(body): Json<DevLinkRequest>,
) -> Response {
    let src = match std::fs::canonicalize(&body.path) {
        Ok(p) => p,
        Err(e) => {
            return plugin_err(
                StatusCode::BAD_REQUEST,
                "invalid_path",
                &format!("invalid path: {e}"),
            )
        }
    };

    let manifest_path = src.join("plugin.json");
    let Ok(content) = std::fs::read_to_string(&manifest_path) else {
        return plugin_err(StatusCode::BAD_REQUEST, "manifest_missing", "plugin.json not found");
    };
    let manifest: PluginManifest = match serde_json::from_str(&content) {
        Ok(m) => m,
        Err(e) => {
            return plugin_err(
                StatusCode::BAD_REQUEST,
                "invalid_manifest",
                &format!("invalid plugin.json: {e}"),
            )
        }
    };

    if let Err(e) = pm.validate_for_host(&manifest) {
        return plugin_err(StatusCode::BAD_REQUEST, "dev_link_failed", &e);
    }
    if let Err(e) = require_native_approval(&manifest, body.approve_native) {
        return native_approval_response(&e)
            .unwrap_or_else(|| plugin_err(StatusCode::BAD_REQUEST, "dev_link_failed", &e));
    }
    if let Err(e) = pm.prepare_binary(&src, &manifest) {
        return plugin_err(StatusCode::BAD_REQUEST, "dev_link_failed", &e);
    }

    let link = pm.plugin_dir.join(&manifest.id);
    let operation_lock = pm.operation_lock(&manifest.id);
    let _operation = operation_lock.write_owned().await;
    if platform_fs::path_exists_or_symlink(&link) {
        if std::fs::symlink_metadata(&link).is_ok_and(|metadata| metadata.file_type().is_dir()) {
            return plugin_err(
                StatusCode::CONFLICT,
                "directory_conflict",
                "a real plugin directory already exists",
            );
        }
        if let Err(e) = pm.kill_plugin_processes(&manifest.id).await {
            return plugin_err(StatusCode::CONFLICT, "dev_link_failed", &e);
        }
        if let Err(e) = platform_fs::remove_symlink_or_file(&link) {
            return plugin_err(StatusCode::CONFLICT, "dev_link_failed", &e);
        }
    }

    if let Err(e) = std::fs::create_dir_all(&pm.plugin_dir) {
        return plugin_err(StatusCode::INTERNAL_SERVER_ERROR, "dev_link_failed", &e.to_string());
    }
    if let Err(e) = platform_fs::create_dir_symlink(&src, &link) {
        return plugin_err(StatusCode::INTERNAL_SERVER_ERROR, "dev_link_failed", &e);
    }

    pm.registry.insert(
        manifest.id.clone(),
        PluginInfo {
            manifest: manifest.clone(),
            install_date: None,
            state: PluginStateValue::Active,
            error: None,
            is_dev_link: true,
        },
    );

    Json(manifest).into_response()
}

pub async fn install_from_dir(
    State(pm): State<PluginManagerState>,
    Json(body): Json<InstallDirRequest>,
) -> Response {
    let src = match std::fs::canonicalize(&body.path) {
        Ok(p) => p,
        Err(e) => {
            return plugin_err(
                StatusCode::BAD_REQUEST,
                "invalid_path",
                &format!("invalid path: {e}"),
            )
        }
    };
    if !src.is_dir() {
        return plugin_err(StatusCode::BAD_REQUEST, "not_a_directory", "path is not a directory");
    }

    match pm.install_from_dir_with_approval(&src, body.dev_link, body.approve_native).await {
        Ok(manifest) => Json(manifest).into_response(),
        Err(e) => {
            if let Some(response) = native_approval_response(&e) {
                return response;
            }
            let status = if e.contains("already installed") {
                StatusCode::CONFLICT
            } else if e.starts_with("failed to copy")
                || e.starts_with("failed to validate copied")
                || e.starts_with("failed to create plugin directory")
                || e.starts_with("failed to create development link")
            {
                StatusCode::INTERNAL_SERVER_ERROR
            } else {
                StatusCode::BAD_REQUEST
            };
            plugin_err(status, "install_failed", &format!("folder install failed: {e}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{dev_link_plugin, plugin_asset};
    use crate::plugin::manager::PluginManager;
    use crate::plugin::types::{DevLinkRequest, PluginInfo, PluginManifest, PluginStateValue};
    use axum::{extract::State, http::StatusCode, Json};
    use dashmap::DashMap;
    use std::path::Path;
    use std::sync::Arc;

    fn test_manager(root: &Path) -> Arc<PluginManager> {
        Arc::new(PluginManager {
            plugin_dir: root.join("plugins"),
            data_dir: root.join("plugin-data"),
            registry: DashMap::new(),
            processes: DashMap::new(),
            operation_locks: DashMap::new(),
            host_target: crate::plugin::HostTarget::current(),
            host_origin: "http://127.0.0.1:8999".into(),
            host_version: env!("CARGO_PKG_VERSION").into(),
            host_mode: "test".into(),
        })
    }

    fn write_plugin_source(root: &Path, id: &str) -> std::path::PathBuf {
        let src = root.join("src").join(id);
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("plugin.json"),
            format!(r#"{{"id":"{id}","name":"Test Plugin","version":"1.0.0"}}"#),
        )
        .unwrap();
        src
    }

    fn test_plugin_info(id: &str, is_dev_link: bool) -> PluginInfo {
        PluginInfo {
            manifest: PluginManifest {
                id: id.into(),
                name: "Test".into(),
                version: "1.0.0".into(),
                min_app_version: None,
                description: None,
                icon: None,
                entry: None,
                bin: None,
                commands: None,
                styles: None,
                permissions: None,
                category: None,
                targets: None,
                show_in_toolbar: None,
                events: None,
                keyboard_api_version: None,
            },
            install_date: None,
            state: PluginStateValue::Active,
            error: None,
            is_dev_link,
        }
    }

    // 验证 dev-link API 遇到真实目录冲突时不会删除原目录。
    #[tokio::test]
    async fn dev_link_plugin_conflicts_with_existing_real_directory_without_deleting_it() {
        let tmp = tempfile::tempdir().unwrap();
        let manager = test_manager(tmp.path());
        let src = write_plugin_source(tmp.path(), "real-dir-plugin");
        let existing = manager.plugin_dir.join("real-dir-plugin");
        std::fs::create_dir_all(&existing).unwrap();
        std::fs::write(existing.join("sentinel.txt"), "do not delete").unwrap();

        let response = dev_link_plugin(
            State(Arc::clone(&manager)),
            Json(DevLinkRequest {
                path: src.to_string_lossy().into_owned(),
                approve_native: false,
            }),
        )
        .await;

        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert!(existing.join("sentinel.txt").is_file());
        assert!(!existing.is_symlink());
        assert!(!manager.registry.contains_key("real-dir-plugin"));
    }

    #[tokio::test]
    async fn plugin_asset_sets_nosniff_and_private_cache_for_normal_plugin() {
        let tmp = tempfile::tempdir().unwrap();
        let manager = test_manager(tmp.path());
        let plugin_id = "normal-plugin";
        let plugin_dir = manager.plugin_dir.join(plugin_id);
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::write(plugin_dir.join("main.js"), "console.log('hi')").unwrap();
        manager.registry.insert(plugin_id.to_string(), test_plugin_info(plugin_id, false));

        let response = plugin_asset(
            axum::extract::Path((plugin_id.to_string(), "main.js".to_string())),
            State(Arc::clone(&manager)),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers().get("X-Content-Type-Options").unwrap(), "nosniff");
        assert_eq!(response.headers().get("Cache-Control").unwrap(), "private, max-age=3600");
    }

    #[tokio::test]
    async fn plugin_asset_sets_no_cache_for_dev_link_plugin() {
        let tmp = tempfile::tempdir().unwrap();
        let manager = test_manager(tmp.path());
        let plugin_id = "dev-plugin";
        let plugin_dir = manager.plugin_dir.join(plugin_id);
        std::fs::create_dir_all(&plugin_dir).unwrap();
        std::fs::write(plugin_dir.join("main.js"), "console.log('hi')").unwrap();
        manager.registry.insert(plugin_id.to_string(), test_plugin_info(plugin_id, true));

        let response = plugin_asset(
            axum::extract::Path((plugin_id.to_string(), "main.js".to_string())),
            State(Arc::clone(&manager)),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers().get("Cache-Control").unwrap(), "no-cache");
    }
}
