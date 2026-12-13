use super::*;
use std::fs;
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) {
    let out = git_command().args(args).current_dir(dir).output().unwrap();
    assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
}

fn init_repo() -> TempDir {
    let tmp = TempDir::new().unwrap();
    git(tmp.path(), &["init", "-q"]);
    git(tmp.path(), &["config", "user.email", "test@example.com"]);
    git(tmp.path(), &["config", "user.name", "test"]);
    tmp
}

/// Status entries as sorted `(path, status)` pairs.
fn status_pairs(dir: &Path) -> Vec<(String, String)> {
    let mut files = git_status_files(dir).expect("expected a git repository");
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.into_iter().map(|f| (f.path, f.status)).collect()
}

fn pair(path: &str, status: &str) -> (String, String) {
    (path.to_string(), status.to_string())
}

#[test]
fn git_status_paths_are_relative_to_repo_root() {
    let tmp = init_repo();
    let root = tmp.path();
    fs::create_dir(root.join("sub")).unwrap();
    fs::write(root.join("sub/a.txt"), "a\n").unwrap();
    fs::write(root.join("b.txt"), "b\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "init"]);

    fs::write(root.join("sub/a.txt"), "a2\n").unwrap();
    fs::write(root.join("new.txt"), "n\n").unwrap();

    assert_eq!(
        status_pairs(root),
        vec![pair("new.txt", "untracked"), pair("sub/a.txt", "modified")]
    );
}

#[test]
fn git_status_from_subdirectory_is_relative_to_cwd() {
    let tmp = init_repo();
    let root = tmp.path();
    fs::create_dir(root.join("sub")).unwrap();
    fs::write(root.join("sub/a.txt"), "a\n").unwrap();
    fs::write(root.join("b.txt"), "b\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "init"]);

    fs::write(root.join("sub/a.txt"), "a2\n").unwrap();
    fs::write(root.join("b.txt"), "b2\n").unwrap();

    let sub = root.join("sub");
    assert_eq!(status_pairs(&sub), vec![pair("a.txt", "modified")]);
}

#[test]
fn git_status_rename_uses_destination_path() {
    let tmp = init_repo();
    let root = tmp.path();
    fs::write(root.join("old.txt"), "content long enough for rename detection 0123456789\n")
        .unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "init"]);
    git(root, &["mv", "old.txt", "renamed.txt"]);

    assert_eq!(status_pairs(root), vec![pair("renamed.txt", "renamed")]);
}

#[test]
fn git_status_rename_inside_subdirectory() {
    let tmp = init_repo();
    let root = tmp.path();
    fs::create_dir(root.join("sub")).unwrap();
    fs::write(root.join("sub/old.txt"), "content long enough for rename detection 0123456789\n")
        .unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "init"]);
    git(root, &["mv", "sub/old.txt", "sub/new.txt"]);

    assert_eq!(status_pairs(&root.join("sub")), vec![pair("new.txt", "renamed")]);
}

#[test]
fn git_status_preserves_unicode_paths() {
    let tmp = init_repo();
    let root = tmp.path();
    fs::write(root.join("中文文件.txt"), "u\n").unwrap();

    assert_eq!(status_pairs(root), vec![pair("中文文件.txt", "untracked")]);
}

// `>` is not a legal filename character on Windows, so such paths cannot
// exist there and this scenario is only reachable on Unix.
#[test]
#[cfg(not(windows))]
fn git_status_preserves_paths_containing_arrow() {
    let tmp = init_repo();
    let root = tmp.path();
    fs::write(root.join("weird -> name.txt"), "w\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "init"]);
    fs::write(root.join("weird -> name.txt"), "w2\n").unwrap();

    assert_eq!(status_pairs(root), vec![pair("weird -> name.txt", "modified")]);
}

#[test]
fn git_status_outside_repository_is_none() {
    let tmp = TempDir::new().unwrap();
    assert!(git_status_files(tmp.path()).is_none());
}
