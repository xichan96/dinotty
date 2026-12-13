use super::{is_sensitive, is_sensitive_workspace_target};
use std::path::Path as FsPath;

#[test]
fn root_browsable_but_not_workspace_target() {
    let root = FsPath::new("/");
    assert!(!is_sensitive(root));
    assert!(is_sensitive_workspace_target(root));
}

#[test]
fn system_dirs_and_descendants_sensitive() {
    for path in ["/etc", "/etc/ssh", "/usr/bin", "/proc/1"] {
        let path = FsPath::new(path);
        assert!(is_sensitive(path));
        assert!(is_sensitive_workspace_target(path));
    }
}

#[test]
fn sibling_prefixes_not_sensitive() {
    for path in ["/etcfoo", "/home/user", "/Volumes/Dev", "/usrlocal"] {
        let path = FsPath::new(path);
        assert!(!is_sensitive(path));
        assert!(!is_sensitive_workspace_target(path));
    }
}
