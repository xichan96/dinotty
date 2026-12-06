use std::path::PathBuf;

use super::protocol::{read_frame, write_frame};
use super::registry;
use super::uri::{file_uri_to_path, path_to_file_uri};

#[tokio::test]
async fn protocol_roundtrip() {
    let mut bytes = Vec::new();
    write_frame(&mut bytes, br#"{"jsonrpc":"2.0"}"#).await.unwrap();

    let mut reader = tokio::io::BufReader::new(std::io::Cursor::new(bytes));
    let frame = read_frame(&mut reader).await.unwrap().unwrap();
    assert_eq!(frame, br#"{"jsonrpc":"2.0"}"#);
    assert!(read_frame(&mut reader).await.unwrap().is_none());
}

#[tokio::test]
async fn protocol_reads_the_declared_byte_length() {
    let payload = "{\"text\":\"héllo 😀\"}";
    let mut bytes = Vec::new();
    write_frame(&mut bytes, payload.as_bytes()).await.unwrap();
    // A second frame must not be consumed with the first.
    write_frame(&mut bytes, br#"{"id":2}"#).await.unwrap();

    let mut reader = tokio::io::BufReader::new(std::io::Cursor::new(bytes));
    let first = read_frame(&mut reader).await.unwrap().unwrap();
    let second = read_frame(&mut reader).await.unwrap().unwrap();
    assert_eq!(String::from_utf8(first).unwrap(), payload);
    assert_eq!(second, br#"{"id":2}"#);
}

#[tokio::test]
async fn protocol_rejects_a_missing_content_length() {
    let mut reader =
        tokio::io::BufReader::new(std::io::Cursor::new(b"Content-Type: x\r\n\r\n{}".to_vec()));
    assert!(read_frame(&mut reader).await.is_err());
}

#[test]
fn file_uri_roundtrip_preserves_special_characters() {
    let path = std::env::temp_dir().join("dinotty lsp #1 café.rs");
    let uri = path_to_file_uri(&path).unwrap();
    assert!(uri.starts_with("file://"));
    assert!(!uri.contains(' '));
    assert_eq!(file_uri_to_path(&uri).unwrap(), path);
}

#[test]
fn non_file_uris_are_rejected() {
    assert!(file_uri_to_path("jdt://contents/java.base/java.lang/String.class").is_none());
    assert!(file_uri_to_path("https://example.com/a.rs").is_none());
}

#[test]
fn registry_maps_supported_languages() {
    assert!(registry::candidates("rust").is_some());
    assert!(registry::candidates("typescript").is_some());
    assert!(registry::candidates("python").is_some());
    assert!(registry::candidates("go").is_some());
    assert!(registry::candidates("c").is_none());
    assert_eq!(registry::program_hint("rust"), "rust-analyzer");
}

/// The `PATH` this server was started with is searched before anything found
/// on its own (the cached login-shell `PATH`, well-known directories): a server
/// started from a terminal must use the toolchain its `PATH` names.
#[test]
fn the_servers_own_path_is_searched_first() {
    let own: Vec<PathBuf> = std::env::var_os("PATH").map_or_else(Vec::new, |path| {
        std::env::split_paths(&path).filter(|dir| dir.is_absolute()).collect()
    });
    let mut expected: Vec<PathBuf> = Vec::new();
    for dir in own {
        if !expected.contains(&dir) {
            expected.push(dir);
        }
    }
    let search: Vec<PathBuf> = registry::environment_path()
        .map_or_else(Vec::new, |path| std::env::split_paths(&path).collect());

    assert!(
        search.starts_with(&expected),
        "the server's own PATH is not searched first.\n  own PATH:     {expected:?}\n  search order: {search:?}"
    );
}
