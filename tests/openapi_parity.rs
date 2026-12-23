//! The `OpenAPI` document and the route table must describe the same public API.
//!
//! `docs/openapi.yaml` is hand-written, so nothing stops a new route from
//! appearing without a spec entry (or a spec entry from outliving its route).
//! This test extracts every `.route(path, methods)` from the shared builders
//! plus the two composition roots and compares the set with the spec's
//! path/method pairs.
//!
//! Public here means what external clients can call: `/api/**`, `/ws*`,
//! `/mcp/**`, and the operational probes. Static assets, the relay, and the
//! preview proxy are host plumbing and stay out of the spec.
//!
//! The parse is deliberately line/shape based rather than Rust AST parsing:
//! route tables use one call per path with a short method chain, and a miss
//! is caught by the other direction of the comparison.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use regex::Regex;

/// Files that define routes: the shared builders mounted by both hosts, then
/// the host-local route tables. Keep this in step with
/// `tests/router_parity.rs::SHARED_BUILDERS`.
const ROUTE_SOURCES: &[&str] = &[
    "src/ws/router.rs",
    "src/events/router.rs",
    "src/workspace_mgmt/router.rs",
    "src/history.rs",
    "src/update_check.rs",
    "src/api/clipboard.rs",
    "src/api/shells.rs",
    "src/tabs/router.rs",
    "src/workspace/router.rs",
    "src/settings/router.rs",
    "src/templates/router.rs",
    "src/workflow/router.rs",
    "src/openapi.rs",
    "src/plugin/router.rs",
    "src/proxy/router.rs",
    "src/token.rs",
    "src/lsp/router.rs",
    "src/health.rs",
    "src/main.rs",
    "src-tauri/src/embedded_server/router.rs",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("could not read {}: {e}", path.display()))
}

/// Drop `#[cfg(test)]` modules: they mount mock routes that are not served.
fn without_tests(source: &str) -> &str {
    source.split("#[cfg(test)]").next().unwrap_or(source)
}

fn is_public(path: &str) -> bool {
    // The external proxy gateway forwards arbitrary methods to arbitrary
    // upstream paths; it has no operation shape to describe.
    if path == "/api/proxy" {
        return false;
    }
    path.starts_with("/api/")
        || path.starts_with("/ws")
        || path.starts_with("/mcp/")
        || matches!(path, "/healthz" | "/readyz" | "/metrics")
}

fn normalize(path: &str) -> String {
    // axum uses `:id` and `*rest`; OpenAPI spells both `{id}`.
    let mut out = String::with_capacity(path.len());
    let mut chars = path.chars().peekable();
    while let Some(c) = chars.next() {
        if c == ':' || c == '*' {
            let mut name = String::new();
            while let Some(&next) = chars.peek() {
                if next.is_ascii_alphanumeric() || next == '_' {
                    name.push(next);
                    chars.next();
                } else {
                    break;
                }
            }
            out.push('{');
            out.push_str(&name);
            out.push('}');
        } else {
            out.push(c);
        }
    }
    out
}

/// Split `s` on commas that are not inside parentheses, brackets, braces, or
/// string literals.
fn split_top_level(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts.into_iter().map(str::trim).filter(|p| !p.is_empty()).collect()
}

/// `source[start]` is `(`; return the index of its matching `)`.
fn matching_paren(source: &str, start: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, c) in source.char_indices().skip_while(|(i, _)| *i < start) {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn resolve_path(expr: &str, consts: &BTreeMap<String, String>) -> Option<String> {
    let expr = expr.trim();
    if expr.starts_with('"') && expr.ends_with('"') && expr.len() >= 2 {
        return Some(expr[1..expr.len() - 1].to_string());
    }
    let name = expr.split("::").last()?.trim();
    consts.get(name).cloned()
}

fn route_set() -> BTreeSet<(String, String)> {
    let method_re = Regex::new(r"(?:^|\.)(get|post|put|delete|patch|head|options)\s*\(").unwrap();
    let const_re =
        Regex::new(r#"const\s+([A-Za-z_][A-Za-z0-9_]*)\s*:\s*&str\s*=\s*"([^"]+)""#).unwrap();
    let root = repo_root();
    let mut operations = BTreeSet::new();

    for relative in ROUTE_SOURCES {
        let path = root.join(relative);
        let source = read(&path);
        let source = without_tests(&source);
        let consts: BTreeMap<String, String> =
            const_re.captures_iter(source).map(|c| (c[1].to_string(), c[2].to_string())).collect();

        for mat in source.match_indices(".route(") {
            let open = mat.0 + ".route".len();
            let Some(close) = matching_paren(source, open) else {
                panic!("{relative}: unbalanced .route( at byte {}", mat.0);
            };
            let args = split_top_level(&source[open + 1..close]);
            assert!(args.len() >= 2, "{relative}: .route needs a path and a handler");
            let Some(spec_path) = resolve_path(args[0], &consts) else {
                panic!("{relative}: cannot resolve route path `{}`", args[0]);
            };
            if !is_public(&spec_path) {
                continue;
            }
            let methods: Vec<String> =
                method_re.captures_iter(args[1]).map(|c| c[1].to_ascii_uppercase()).collect();
            assert!(
                !methods.is_empty(),
                "{relative}: no HTTP method found for `{spec_path}` in `{}`",
                args[1]
            );
            let normalized = normalize(&spec_path);
            for method in methods {
                operations.insert((normalized.clone(), method));
            }
        }
    }
    operations
}

/// `(path, method)` pairs declared in the spec. The document is formatted with
/// path keys at two spaces and operation keys at four, which this reads
/// directly; a reformat that changes that shape fails the comparison loudly.
fn spec_set() -> BTreeSet<(String, String)> {
    let source = read(&repo_root().join("docs/openapi.yaml"));
    let path_re = Regex::new(r"^  (/[^:]+):\s*$").unwrap();
    let method_re = Regex::new(r"^    (get|post|put|delete|patch|head|options):\s*$").unwrap();
    let mut operations = BTreeSet::new();
    let mut current: Option<String> = None;
    for line in source.lines() {
        if let Some(c) = path_re.captures(line) {
            current = Some(c[1].to_string());
        } else if let Some(c) = method_re.captures(line) {
            let path = current.clone().unwrap_or_else(|| {
                panic!("spec: method `{}` appears before any path", &c[1]);
            });
            operations.insert((path, c[1].to_ascii_uppercase()));
        }
    }
    operations
}

#[test]
fn every_public_route_is_in_the_spec_and_every_spec_entry_is_mounted() {
    let routes = route_set();
    let spec = spec_set();
    assert!(!routes.is_empty(), "route scan found nothing; the parser drifted");

    let missing: Vec<_> = routes.difference(&spec).collect();
    let orphaned: Vec<_> = spec.difference(&routes).collect();
    assert!(
        missing.is_empty() && orphaned.is_empty(),
        "OpenAPI spec and the public route table disagree.\n\
         Missing from docs/openapi.yaml ({}):\n{}\n\
         In the spec but not mounted ({}):\n{}",
        missing.len(),
        missing.iter().map(|(p, m)| format!("  {m} {p}")).collect::<Vec<_>>().join("\n"),
        orphaned.len(),
        orphaned.iter().map(|(p, m)| format!("  {m} {p}")).collect::<Vec<_>>().join("\n"),
    );
}
