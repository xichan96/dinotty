use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;

use super::*;
use crate::lsp::uri::path_to_file_uri;

static UNIQUE: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let id = UNIQUE.fetch_add(1, Ordering::Relaxed);
    let path =
        std::env::temp_dir().join(format!("dinotty-lsp-{label}-{}-{id}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn initialize_gets_the_pane_root() {
    let mut message = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "capabilities": {} },
    });
    rewrite_initialize(
        &mut message,
        Path::new("/tmp/project"),
        "file:///tmp/project",
        "project",
        "rust",
    );

    assert_eq!(message.pointer("/params/rootUri").unwrap(), "file:///tmp/project");
    assert_eq!(message.pointer("/params/workspaceFolders/0/name").unwrap(), "project");
    assert!(message.pointer("/params/processId").unwrap().is_u64());
    assert_eq!(
        message.pointer("/params/capabilities/workspace/configuration").unwrap(),
        &json!(true)
    );
    assert_eq!(
        message.pointer("/params/capabilities/workspace/workspaceFolders").unwrap(),
        &json!(true)
    );
}

#[test]
fn server_requests_are_answered_locally() {
    let message = json!({ "params": { "items": [{}, {}, {}] } });
    let answer = answer_server_request(
        "workspace/configuration",
        &message,
        "file:///tmp/project",
        "project",
    )
    .unwrap()
    .unwrap();
    assert_eq!(answer, json!([null, null, null]));

    let folders = answer_server_request(
        "workspace/workspaceFolders",
        &json!({}),
        "file:///tmp/project",
        "project",
    )
    .unwrap()
    .unwrap();
    assert_eq!(folders[0]["uri"], "file:///tmp/project");

    let edit =
        answer_server_request("workspace/applyEdit", &json!({}), "file:///tmp/project", "project")
            .unwrap()
            .unwrap();
    assert_eq!(edit["applied"], json!(false));

    let unknown = answer_server_request(
        "workspace/somethingNew",
        &json!({}),
        "file:///tmp/project",
        "project",
    )
    .unwrap();
    assert!(unknown.is_err());
}

#[test]
fn capability_registration_is_left_to_monaco() {
    assert!(answer_server_request(
        "client/registerCapability",
        &json!({}),
        "file:///tmp/project",
        "project",
    )
    .is_none());
}

#[test]
fn command_execution_is_blocked() {
    assert!(is_blocked_method("workspace/executeCommand"));
    assert!(is_blocked_method("window/showMessageRequest"));
    assert!(!is_blocked_method("textDocument/definition"));
    assert!(is_allowed_method("textDocument/didChange"));
    assert!(is_allowed_method("$/cancelRequest"));
}

#[test]
fn document_uris_must_stay_inside_the_root() {
    let root = temp_dir("inside");
    let inside = root.join("main.rs");
    std::fs::write(&inside, "fn main() {}").unwrap();
    let inside_uri = path_to_file_uri(&inside).unwrap();
    assert!(validate_uri(&inside_uri, &root, true).is_ok());

    let outside = temp_dir("outside").join("secret.rs");
    std::fs::write(&outside, "secret").unwrap();
    let outside_uri = path_to_file_uri(&outside).unwrap();
    assert!(validate_uri(&outside_uri, &root, true).is_err());

    let _ = std::fs::remove_dir_all(&root);
    if let Some(parent) = outside.parent() {
        let _ = std::fs::remove_dir_all(parent);
    }
}
