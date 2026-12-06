//! How many handlers still build an error body by hand.
//!
//! `src/error.rs` defines the one envelope: `{"error":{"code","message"}}`.
//! `json_err` and the workspace handlers now produce it, but most modules still
//! assemble `{"error": ...}` themselves or only carry a message through
//! `json_err`.
//!
//! This test counts those older sites. The numbers may go down as modules
//! migrate — lower the constants with each migration PR — but must never go
//! up: a new handler that hand-builds an error body is a regression, however
//! reasonable the JSON looks at the time.
//!
//! When the migration is done, delete this test and `json_err` together.

use std::fs;
use std::path::Path;

/// `"error":` literals outside `src/error.rs`.
const MAX_ERROR_LITERALS: usize = 149;
/// Calls to `json_err(`, which still only carries a status and a message.
const MAX_JSON_ERR_CALLSITES: usize = 192;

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
    let mut callsites = 0;
    for path in files {
        if path == root.join("src").join("error.rs") {
            continue;
        }
        let source = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("could not read {}: {error}", path.display()));
        literals += source.matches("\"error\":").count();
        for line in source.lines() {
            if line.contains("json_err(") && !line.contains("fn json_err") {
                callsites += line.matches("json_err(").count();
            }
        }
    }

    assert!(
        literals <= MAX_ERROR_LITERALS,
        "hand-built `\"error\":` literals went from {MAX_ERROR_LITERALS} to {literals}. \
         Use `crate::error::AppError` instead."
    );
    assert!(
        callsites <= MAX_JSON_ERR_CALLSITES,
        "`json_err(` call sites went from {MAX_JSON_ERR_CALLSITES} to {callsites}. \
         Return `Result<_, AppError>` (or `AppError` directly) instead of adding one; \
         migrating a module lowers this number."
    );
}
