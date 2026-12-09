//! Handlers must not build an error body by hand.
//!
//! `src/error.rs` defines the one HTTP envelope: `{"error":{"code","message"}}`,
//! produced by `AppError`. The migration off `json_err` and the per-module
//! `{"error": ...}` literals is done, so this test now guards what is left:
//! the few `"error":` literals that are *not* HTTP error bodies.
//!
//! Every remaining site is either a WebSocket/JSON-RPC protocol frame
//! (`agent.rs`, `lsp/ws.rs`) or a test string. A new site means either a
//! handler that hand-builds its refusal — a regression — or a new protocol
//! frame; the constant is meant to move only for the latter, deliberately.

use std::fs;
use std::path::Path;

/// `"error":` literals outside `src/error.rs`: 4 protocol frames, 4 test strings.
const MAX_ERROR_LITERALS: usize = 8;

fn rust_files(dir: &Path, files: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            files.push(path);
        }
    }
}

#[test]
fn handlers_do_not_add_hand_built_error_bodies() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);

    let mut literals = 0;
    for path in files {
        if path == root.join("src").join("error.rs") {
            continue;
        }
        let source = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("could not read {}: {error}", path.display()));
        literals += source.matches("\"error\":").count();
    }

    assert!(
        literals <= MAX_ERROR_LITERALS,
        "hand-built `\"error\":` literals went from {MAX_ERROR_LITERALS} to {literals}. \
         Use `crate::error::AppError` instead."
    );
}
