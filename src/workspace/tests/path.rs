use super::super::{
    is_user_path, normalize_join, path_must_be_under, resolve_user_path, suffixed_upload_name,
};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

#[test]
fn normalize_join_rejects_parent_dir() {
    let tmp = TempDir::new().unwrap();
    let result = normalize_join(tmp.path(), "../etc/passwd");
    assert!(result.is_err());
}

#[test]
fn normalize_join_rejects_nested_parent_dir() {
    let tmp = TempDir::new().unwrap();
    let result = normalize_join(tmp.path(), "foo/../../etc");
    assert!(result.is_err());
}

#[test]
fn normalize_join_accepts_normal_subdir() {
    let tmp = TempDir::new().unwrap();
    let result = normalize_join(tmp.path(), "subdir/file.txt").unwrap();
    assert_eq!(result, tmp.path().join("subdir").join("file.txt"));
}

#[test]
fn normalize_join_handles_dot_and_empty() {
    let tmp = TempDir::new().unwrap();
    assert_eq!(normalize_join(tmp.path(), ".").unwrap(), tmp.path().to_path_buf());
    assert_eq!(normalize_join(tmp.path(), "").unwrap(), tmp.path().to_path_buf());
}

#[test]
fn normalize_join_strips_leading_slash() {
    let tmp = TempDir::new().unwrap();
    let result = normalize_join(tmp.path(), "/foo/bar").unwrap();
    assert_eq!(result, tmp.path().join("foo").join("bar"));
}

struct EnvVarGuard {
    name: &'static str,
    previous: Option<OsString>,
}

impl EnvVarGuard {
    fn set(name: &'static str, value: &Path) -> Self {
        let previous = std::env::var_os(name);
        std::env::set_var(name, value);
        Self { name, previous }
    }
}

impl Drop for EnvVarGuard {
    fn drop(&mut self) {
        if let Some(previous) = &self.previous {
            std::env::set_var(self.name, previous);
        } else {
            std::env::remove_var(self.name);
        }
    }
}

#[test]
fn resolve_user_path_expands_temp_tokens() {
    // Point the env tokens at the base std::env::temp_dir() already resolves to.
    // Setting them to a fresh TempDir made parallel tests' TempDir::new() roots
    // nest inside it; when this test dropped it, their files vanished mid-test and
    // tests like prepare_upload_base_maps_unavailable_dir_to_400 flaked in CI.
    let base = std::env::temp_dir();

    #[cfg(windows)]
    {
        let _temp_guard = EnvVarGuard::set("TEMP", &base);
        let _tmp_guard = EnvVarGuard::set("TMP", &base);

        assert_eq!(resolve_user_path(None, "%TEMP%"), base);
        assert_eq!(resolve_user_path(None, "%temp%\\dinotty"), base.join("dinotty"));
        assert_eq!(resolve_user_path(None, "%TMP%/dinotty"), base.join("dinotty"));
        assert_eq!(resolve_user_path(None, "x%TEMP%\\dinotty"), PathBuf::from("x%TEMP%\\dinotty"));
    }

    #[cfg(not(windows))]
    {
        let _guard = EnvVarGuard::set("TMPDIR", &base);

        assert_eq!(resolve_user_path(None, "$TMPDIR"), base);
        assert_eq!(resolve_user_path(None, "$TMPDIR/dinotty"), base.join("dinotty"));
        assert_eq!(resolve_user_path(None, "${TMPDIR}/dinotty"), base.join("dinotty"));
        assert_eq!(resolve_user_path(None, "$TMPDIR//dinotty"), base.join("dinotty"));
        assert_eq!(
            resolve_user_path(None, "$TMPDIRish/dinotty"),
            PathBuf::from("$TMPDIRish/dinotty")
        );
        assert_eq!(resolve_user_path(None, "x$TMPDIR/dinotty"), PathBuf::from("x$TMPDIR/dinotty"));
    }
}

#[test]
fn is_user_path_recognizes_tilde_and_absolute() {
    // `Path::is_absolute` is prefix-aware on Windows, so a Unix-style `/tmp`
    // path is not absolute there; assert with a platform-native absolute path.
    let absolute = if cfg!(windows) { r"C:\tmp\a.txt" } else { "/tmp/a.txt" };
    assert!(is_user_path(absolute));
    assert!(is_user_path("~/notes.md"));
    assert!(is_user_path("  ~  "));
    assert!(!is_user_path("src/main.rs"));
    assert!(!is_user_path("./src/main.rs"));
    // `~user` is a shell user-path form, not a home expansion we support here;
    // it must not be treated as an absolute path.
    assert!(!is_user_path("~user/notes.md"));
}

#[test]
fn path_must_be_under_accepts_child() {
    let tmp = TempDir::new().unwrap();
    let child = tmp.path().join("sub");
    fs::create_dir(&child).unwrap();
    assert!(path_must_be_under(tmp.path(), &child).is_ok());
}

#[test]
fn path_must_be_under_rejects_outside() {
    let tmp1 = TempDir::new().unwrap();
    let tmp2 = TempDir::new().unwrap();
    assert!(path_must_be_under(tmp1.path(), tmp2.path()).is_err());
}

#[test]
fn suffixed_upload_name_preserves_tar_gz() {
    assert_eq!(suffixed_upload_name("archive.tar.gz", 1), "archive (1).tar.gz");
}

#[test]
fn suffixed_upload_name_preserves_tar_bz2() {
    assert_eq!(suffixed_upload_name("archive.tar.bz2", 2), "archive (2).tar.bz2");
}

#[test]
fn suffixed_upload_name_handles_single_extension() {
    assert_eq!(suffixed_upload_name("note.txt", 1), "note (1).txt");
}

#[test]
fn suffixed_upload_name_handles_no_extension() {
    assert_eq!(suffixed_upload_name("README", 1), "README (1)");
}

#[test]
fn suffixed_upload_name_keeps_only_allowed_compounds() {
    assert_eq!(suffixed_upload_name("a.b.pdf", 1), "a.b (1).pdf");
}

#[test]
fn suffixed_upload_name_dotfile_compound_falls_back_without_empty_stem() {
    let suffixed = suffixed_upload_name(".tar.gz", 1);
    assert_eq!(suffixed, ".tar (1).gz");
    assert!(!suffixed.starts_with(" (1)"));
}
