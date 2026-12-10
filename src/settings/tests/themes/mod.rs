//! Endpoint-level tests for the theme-file routes.
//!
//! These write into a real `config_dir()/themes` directory, isolated from the
//! user's own config by `DINOTTY_CONFIG_SUFFIX`.

use axum::extract::{Path, Query};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;

use crate::settings::themes::InstallQuery;
use crate::settings::{
    delete_theme, get_theme_registry, get_themes, install_registry_theme, post_theme, themes_dir,
    ThemeFile,
};

mod read;
mod registry;
mod write;

/// Isolates these tests from the user's real config directory. Named after this
/// feature so a stray directory is obvious.
const TEST_SUFFIX: &str = "-themes-endpoints-tests";

/// Point `config_dir()` at a scratch directory, clear the registry setting, and
/// start from a clean slate.
fn scratch_dir() -> (crate::test_support::EnvGuard, std::path::PathBuf) {
    let env = crate::test_support::EnvGuard::new(&[
        "DINOTTY_CONFIG_SUFFIX",
        "DINOTTY_THEMES_REGISTRY_URL",
    ]);
    std::env::set_var("DINOTTY_CONFIG_SUFFIX", TEST_SUFFIX);
    // A stray value from the developer's shell would turn the "unconfigured"
    // tests into network calls.
    std::env::remove_var("DINOTTY_THEMES_REGISTRY_URL");
    let dir = themes_dir();
    let _ = std::fs::remove_dir_all(&dir);
    (env, dir)
}

/// `count` distinct valid colours, as a JSON array.
fn palette_json_n(count: usize) -> String {
    let slots: Vec<String> =
        (0..count).map(|i| format!("\"#{:02x}{:02x}{:02x}\"", i * 17, i * 17, i * 17)).collect();
    format!("[{}]", slots.join(","))
}

fn palette_json() -> String {
    palette_json_n(16)
}

fn quoted(value: &str) -> String {
    format!("\"{value}\"")
}

/// A theme document built from exactly the fields given.
///
/// Composing rather than string-surgery (deleting a substring) is what lets a
/// test leave one field out *without* also leaving a trailing comma — which
/// would make the document fail as malformed JSON rather than as a missing
/// field, i.e. pass the test for the wrong reason.
fn body_with(fields: &[(&str, String)]) -> String {
    let pairs: Vec<String> =
        fields.iter().map(|(key, value)| format!("\"{key}\":{value}")).collect();
    format!("{{{}}}", pairs.join(","))
}

/// A complete, valid theme with the given name.
fn theme_body(name: &str) -> String {
    body_with(&[
        ("name", quoted(name)),
        ("foreground", quoted("#ffffff")),
        ("background", quoted("#000000")),
        ("cursor", quoted("#ffffff")),
        ("ansi", palette_json()),
    ])
}

/// The same theme in Ghostty's format, which is what "Export theme" writes.
fn conf_body(name: &str) -> String {
    let mut lines = vec![
        format!("# name = {name}"),
        "foreground = #ffffff".to_string(),
        "background = #000000".to_string(),
        "cursor-color = #ffffff".to_string(),
    ];
    for index in 0..16 {
        lines.push(format!(
            "palette = {index}=#{:02x}{:02x}{:02x}",
            index * 17,
            index * 17,
            index * 17
        ));
    }
    lines.join("\n")
}

fn write_theme_file(dir: &std::path::Path, name: &str, body: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(name), body).unwrap();
}

async fn read_themes() -> (StatusCode, Vec<ThemeFile>) {
    let response = get_themes().await.into_response();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

/// Install a theme the way the frontend does, returning the status and the
/// decoded body (which is `{"error": ...}` on rejection).
async fn install(body: &str, file: Option<&str>) -> (StatusCode, serde_json::Value) {
    let query = Query(InstallQuery { file: file.map(str::to_string) });
    let response = post_theme(query, axum::body::Bytes::from(body.to_string())).await;
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
}

async fn uninstall(id: &str) -> StatusCode {
    delete_theme(Path(id.to_string())).await.into_response().status()
}

async fn install_from_registry(id: &str) -> StatusCode {
    install_registry_theme(Path(id.to_string())).await.into_response().status()
}

async fn read_registry() -> (StatusCode, serde_json::Value) {
    let response = get_theme_registry().await.into_response();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
}

/// The bytes actually on disk, which is what the read path will serve later.
fn stored(id: &str) -> String {
    std::fs::read_to_string(themes_dir().join(format!("{id}.json"))).unwrap()
}

/// A throwaway HTTP server, aborted when the test ends.
///
/// The registry is fetched by URL, so exercising it for real means a real
/// listener — the same shape `tests/remote_servers.rs` uses.
struct TestServer {
    task: tokio::task::JoinHandle<()>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl TestServer {
    fn spawn(listener: tokio::net::TcpListener, app: axum::Router) -> Self {
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self { task }
    }

    /// Serve `document` at `/registry.json`. Returns the server (keep it alive
    /// for the test's duration) and the registry URL to point the setting at.
    async fn registry_index(document: String) -> (Self, String) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let app = axum::Router::new().route(
            "/registry.json",
            get(move || {
                let body = document.clone();
                async move { body }
            }),
        );
        (Self::spawn(listener, app), format!("{origin}/registry.json"))
    }

    /// Serve an index listing one `nord` entry — with `entry_extra` appended,
    /// so a test can add a `sha256` — plus the theme file it points at.
    async fn registry_with(theme: String, entry_extra: &str) -> (Self, String) {
        // Bind first: the index has to name the theme's own address.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let index = format!(
            r#"{{"schema":1,"themes":[{{"id":"nord","name":"Registry Nord","url":"{origin}/nord.json"{entry_extra}}}]}}"#
        );

        let app = axum::Router::new()
            .route(
                "/registry.json",
                get(move || {
                    let body = index.clone();
                    async move { body }
                }),
            )
            .route(
                "/nord.json",
                get(move || {
                    let body = theme.clone();
                    async move { body }
                }),
            );
        (Self::spawn(listener, app), format!("{origin}/registry.json"))
    }
}

/// Computed here rather than borrowed from the module under test, so the check
/// is not self-confirming.
fn sha256_of(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;

    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        let _ = write!(out, "{byte:02x}");
    }
    out
}
