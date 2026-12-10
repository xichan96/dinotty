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
        Json(DevLinkRequest { path: src.to_string_lossy().into_owned(), approve_native: false }),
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
