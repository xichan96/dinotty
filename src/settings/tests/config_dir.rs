use super::super::config_dir;

/// An explicit `DINOTTY_CONFIG_DIR` replaces the platform location, suffix
/// included: this is how a test server keeps its `tokens.json` out of the
/// real configuration directory on every platform.
#[test]
fn explicit_config_dir_override_wins_over_the_platform_location() {
    // Declared before the guard: locals drop in reverse, so the variable is
    // restored before the directory disappears under a concurrent reader.
    let dir = tempfile::Builder::new().prefix("dinotty-config-dir-").tempdir().unwrap();
    let _env = crate::test_support::EnvGuard::new(&["DINOTTY_CONFIG_DIR"]);
    std::env::set_var("DINOTTY_CONFIG_DIR", dir.path());
    assert_eq!(config_dir(), dir.path());
}
