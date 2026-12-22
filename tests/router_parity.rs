//! Guards the split between shared route builders and host-specific routes.
//!
//! Shared API domains expose a generic builder in `dinotty_server` and both
//! composition roots — `src/main.rs` (standalone server) and
//! `src-tauri/src/embedded_server/router.rs` (Tauri desktop) — merge it. The
//! builder is the only place those routes are defined, so the two hosts cannot
//! drift on paths, methods, or handler wiring.
//!
//! Routes that stay host-specific are not whitelisted wholesale; they are
//! recorded in one of two explicit lists:
//!
//! - [`HOST_ONLY`] — a path deliberately mounted by one host only (empty today;
//!   the two API tables cover the same path set).
//! - [`HANDLER_OVERRIDES`] — the same path mounted with different handler
//!   wiring on each host.
//!
//! Everything else must match path-for-path. To add a shared domain, give it a
//! builder and add it to [`SHARED_BUILDERS`]. To add a deliberate asymmetry,
//! record it in the matching list instead of widening a whitelist.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// `(module path as used by the hosts, source file defining the builder)`.
const SHARED_BUILDERS: &[(&str, &str)] = &[
    ("ws", "src/ws/router.rs"),
    ("health", "src/health.rs"),
    ("events", "src/events/router.rs"),
    ("workspace_mgmt", "src/workspace_mgmt/router.rs"),
    ("history", "src/history.rs"),
    ("update_check", "src/update_check.rs"),
    ("clipboard", "src/api/clipboard.rs"),
    ("shells", "src/api/shells.rs"),
    ("tabs", "src/tabs/router.rs"),
    ("workspace", "src/workspace/router.rs"),
    ("settings", "src/settings/router.rs"),
    ("templates", "src/templates/router.rs"),
    ("workflow", "src/workflow/router.rs"),
    ("openapi", "src/openapi.rs"),
    ("plugin", "src/plugin/router.rs"),
    ("proxy", "src/proxy/router.rs"),
    ("token", "src/token.rs"),
    ("lsp", "src/lsp/router.rs"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Host {
    Server,
    Desktop,
}

/// Routes deliberately mounted on one host only.
const HOST_ONLY: &[(Host, &str)] = &[];

/// Same path, different handler wiring. `(path, server marker, desktop marker)`.
///
/// The markers are the handler expressions each host mounts. Update a row when
/// the override is removed or the two hosts are unified; do not delete the test.
///
/// Some rows carry the same marker on both hosts: the handler *names* coincide
/// but resolve to different modules. [`SAME_NAMED_HANDLERS`] pins where each
/// host imports those from, so the expression alone is not taken as proof.
const HANDLER_OVERRIDES: &[(&str, &str, &str)] = &[
    ("/api/auth", "post(login)", "post(check_auth)"),
    ("/api/auth/request-code", "post(request_code)", "post(request_code)"),
    ("/api/auth/check", "get(check_auth)", "get(check_auth_session)"),
    ("/api/auth/logout", "post(logout)", "post(logout)"),
    ("/api/auth/sessions", "get(list_sessions)", "get(list_sessions_handler)"),
    ("/api/auth/sessions/:id", "delete(revoke_session)", "delete(revoke_session_handler)"),
    ("/api/token-configured", "get(token_configured)", "get(token_configured)"),
    ("/api/auto-token", "get(auto_token)", "get(auto_token)"),
    ("/api/token", "get(get_token).put(update_token)", "get(get_token).put(update_token)"),
    ("/api/settings", "put_settings_with_session_ttl", "settings::put_settings"),
    ("/api/info", "get(server_info)", "get(server_info)"),
    // Static asset responses are built against each host's own embedded
    // `StaticFiles`, so `/logo.png` is intentionally host-local.
    ("/logo.png", "StaticFiles::get", "StaticFiles::get"),
];

/// Handlers mounted under the same name by both hosts, but imported from
/// different modules: the server's come from the library's `auth::handlers`,
/// the desktop app's from its own `handlers.rs`. `(name, server use, desktop
/// use)` names the `use` block each host has to list the handler in.
const SAME_NAMED_HANDLERS: &[(&str, &str, &str)] = &[
    ("request_code", "use auth::handlers::{", "use super::handlers::{"),
    ("logout", "use auth::handlers::{", "use super::handlers::{"),
    ("token_configured", "use auth::handlers::{", "use super::handlers::{"),
    ("auto_token", "use auth::handlers::{", "use super::handlers::{"),
    ("get_token", "use auth::handlers::{", "use super::handlers::{"),
    ("update_token", "use auth::handlers::{", "use super::handlers::{"),
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("could not read {}: {e}", path.display()))
}

/// Every `"/api/..."`, `"/ws..."`, or `"/mcp/..."` string literal in a router
/// source file.
///
/// A textual scan rather than a parse: the point is to catch a route that is
/// absent or duplicated, and both are visible in the text. Scanning keeps this
/// working if the surrounding builder style changes.
fn routes_in(path: &Path) -> HashSet<String> {
    let source = read(path);
    let mut found = HashSet::new();
    for prefix in ["\"/api/", "\"/ws", "\"/mcp/", "\"/healthz", "\"/readyz", "\"/metrics"] {
        let mut rest = source.as_str();
        while let Some(start) = rest.find(prefix) {
            rest = &rest[start + 1..];
            let Some(end) = rest[1..].find('"') else { break };
            found.insert(rest[..=end].to_string());
            rest = &rest[end + 1..];
        }
    }
    found
}

fn host_sources() -> (PathBuf, PathBuf) {
    let root = repo_root();
    (root.join("src/main.rs"), root.join("src-tauri/src/embedded_server/router.rs"))
}

fn host_routes() -> (HashSet<String>, HashSet<String>) {
    let (server, desktop) = host_sources();
    (routes_in(&server), routes_in(&desktop))
}

#[test]
fn shared_builders_are_merged_by_both_hosts() {
    let (server_path, desktop_path) = host_sources();
    let server = read(&server_path);
    let desktop = read(&desktop_path);
    for (module, source) in SHARED_BUILDERS {
        // Matched up to the argument list: `token::router` takes the host
        // state, the other builders take nothing.
        let call = format!(".merge({module}::router(");
        assert!(
            server.contains(&call),
            "src/main.rs does not mount the shared `{source}` builder; expected `{call}`"
        );
        assert!(
            desktop.contains(&call),
            "src-tauri/src/embedded_server/router.rs does not mount the shared `{source}` \
             builder; expected `{call}`"
        );
    }
}

#[test]
fn shared_builder_routes_are_not_duplicated_in_hosts() {
    let (server_path, desktop_path) = host_sources();
    let server = routes_in(&server_path);
    let desktop = routes_in(&desktop_path);
    for (_, source) in SHARED_BUILDERS {
        let shared = routes_in(&repo_root().join(source));
        assert!(!shared.is_empty(), "route scan of shared builder `{source}` found nothing");
        for route in shared {
            assert!(
                !server.contains(&route),
                "`{route}` is defined in `{source}` but also hand-mounted in src/main.rs; \
                 merge the shared builder instead of copying a route"
            );
            assert!(
                !desktop.contains(&route),
                "`{route}` is defined in `{source}` but also hand-mounted in the embedded \
                 router; merge the shared builder instead of copying a route"
            );
        }
    }
}

#[test]
fn host_route_sets_match_outside_documented_differences() {
    let (server, desktop) = host_routes();
    let expected_server: HashSet<&str> =
        HOST_ONLY.iter().filter(|(host, _)| *host == Host::Server).map(|(_, path)| *path).collect();
    let expected_desktop: HashSet<&str> = HOST_ONLY
        .iter()
        .filter(|(host, _)| *host == Host::Desktop)
        .map(|(_, path)| *path)
        .collect();

    let only_server: HashSet<&str> = server.difference(&desktop).map(String::as_str).collect();
    let only_desktop: HashSet<&str> = desktop.difference(&server).map(String::as_str).collect();

    assert_eq!(
        only_server, expected_server,
        "API routes mounted only by the server must be listed in HOST_ONLY"
    );
    assert_eq!(
        only_desktop, expected_desktop,
        "API routes mounted only by the desktop app must be listed in HOST_ONLY"
    );
}

/// The reverse of [`host_route_sets_match_outside_documented_differences`]:
/// every route a host still lists in its own source must be a documented
/// override or host-only route. A new hand-mounted route in both hosts used
/// to pass silently, because the two hosts agreed with each other.
#[test]
fn host_local_routes_are_exactly_the_documented_ones() {
    let (server, desktop) = host_routes();
    let scanned = |path: &str| {
        path.starts_with("/api/") || path.starts_with("/ws") || path.starts_with("/mcp/")
    };
    let overrides: HashSet<&str> =
        HANDLER_OVERRIDES.iter().map(|(path, _, _)| *path).filter(|path| scanned(path)).collect();
    let expected = |host: Host| {
        let mut set = overrides.clone();
        set.extend(HOST_ONLY.iter().filter(|(h, _)| *h == host).map(|(_, path)| *path));
        set
    };

    let server_local: HashSet<&str> = server.iter().map(String::as_str).collect();
    let desktop_local: HashSet<&str> = desktop.iter().map(String::as_str).collect();
    assert_eq!(
        server_local,
        expected(Host::Server),
        "src/main.rs lists a route that is neither in a shared builder nor in \
         HANDLER_OVERRIDES/HOST_ONLY; give it a builder or document the override"
    );
    assert_eq!(
        desktop_local,
        expected(Host::Desktop),
        "the embedded router lists a route that is neither in a shared builder nor in \
         HANDLER_OVERRIDES/HOST_ONLY; give it a builder or document the override"
    );
}

/// `/api/info` is a same-named override whose two `server_info` handlers live
/// in different modules: the server's is local to `main.rs`, the desktop's is
/// imported from the static handlers.
#[test]
fn info_is_served_by_each_hosts_own_handler() {
    let (server_path, desktop_path) = host_sources();
    let server = read(&server_path);
    let desktop = read(&desktop_path);
    assert!(
        server.contains("async fn server_info("),
        "src/main.rs no longer defines its own `server_info`"
    );
    assert!(
        use_block_lists(&desktop, "use super::static_handlers::{", "server_info"),
        "the embedded router no longer imports `server_info` from the static handlers"
    );
}

#[test]
fn handler_overrides_keep_their_host_specific_wiring() {
    let (server_path, desktop_path) = host_sources();
    let server = read(&server_path);
    let desktop = read(&desktop_path);
    for (path, server_marker, desktop_marker) in HANDLER_OVERRIDES {
        assert!(server.contains(path), "override `{path}` is missing from src/main.rs");
        assert!(
            server.contains(server_marker),
            "src/main.rs no longer mounts `{server_marker}` for overridden route `{path}`"
        );
        assert!(desktop.contains(path), "override `{path}` is missing from the embedded router");
        assert!(
            desktop.contains(desktop_marker),
            "the embedded router no longer mounts `{desktop_marker}` for overridden route `{path}`"
        );
    }
}

/// Whether `source` lists `name` among the items of the `use` block that opens
/// with `prefix`.
fn use_block_lists(source: &str, prefix: &str, name: &str) -> bool {
    let Some((_, after_prefix)) = source.split_once(prefix) else {
        return false;
    };
    after_prefix
        .split_once("};")
        .map_or(after_prefix, |(items, _)| items)
        .split([',', ' ', '\n', '\t'])
        .any(|item| item == name)
}

#[test]
fn same_named_handlers_are_still_imported_from_different_modules() {
    let (server_path, desktop_path) = host_sources();
    let server = read(&server_path);
    let desktop = read(&desktop_path);
    for (name, server_use, desktop_use) in SAME_NAMED_HANDLERS {
        assert!(
            use_block_lists(&server, server_use, name),
            "src/main.rs no longer imports `{name}` via `{server_use} …`; if both hosts now \
             share one handler, drop its row from HANDLER_OVERRIDES"
        );
        assert!(
            use_block_lists(&desktop, desktop_use, name),
            "the embedded router no longer imports `{name}` via `{desktop_use} …`; if both \
             hosts now share one handler, drop its row from HANDLER_OVERRIDES"
        );
    }
}
