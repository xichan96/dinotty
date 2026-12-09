use super::{
    is_compatible, require_native_approval, resolve_binary, validate_manifest,
    validate_min_app_version, LONG_RUNNING_PERMISSION, NATIVE_EXECUTE_PERMISSION,
    WORKSPACE_READ_PERMISSION, WORKSPACE_WRITE_PERMISSION,
};
use crate::plugin::{
    BinConfig, HostTarget, PluginManifest, ProcessLifecycleConfig, ProcessLifecycleScope,
};
use std::collections::HashMap;

fn manifest(min_app_version: Option<&str>) -> PluginManifest {
    PluginManifest {
        id: "test-plugin".into(),
        name: "Test".into(),
        version: "1.0.0".into(),
        min_app_version: min_app_version.map(str::to_string),
        description: None,
        icon: None,
        entry: None,
        bin: None,
        commands: None,
        styles: None,
        permissions: None,
        category: None,
        targets: None,
        show_in_toolbar: None,
        events: None,
        keyboard_api_version: None,
    }
}

fn minimal_manifest() -> PluginManifest {
    PluginManifest {
        id: "demo".into(),
        name: "Demo".into(),
        version: "0.1.0".into(),
        min_app_version: None,
        description: None,
        icon: None,
        entry: None,
        bin: None,
        commands: None,
        styles: None,
        permissions: None,
        category: None,
        targets: None,
        show_in_toolbar: None,
        events: None,
        keyboard_api_version: None,
    }
}

#[test]
fn min_app_version_uses_semver_ordering() {
    assert!(validate_min_app_version(&manifest(Some("0.17.2")), "0.17.2").is_ok());
    assert!(validate_min_app_version(&manifest(Some("0.18.0")), "0.17.2").is_err());
    assert!(validate_min_app_version(&manifest(Some("not-semver")), "0.17.2").is_err());
}

#[test]
fn lifecycle_deadlines_are_bounded_and_ordered() {
    let mut manifest = manifest(None);
    manifest.bin = Some(BinConfig {
        mode: "cli".into(),
        entry: Some("bin/tool".into()),
        entries: HashMap::new(),
        lifecycle: Some(ProcessLifecycleConfig {
            scope: ProcessLifecycleScope::Host,
            stdin_lease: true,
            shutdown_deadline_ms: 10_000,
            force_kill_after_ms: 15_000,
        }),
    });
    assert!(validate_manifest(&manifest).unwrap_err().contains(NATIVE_EXECUTE_PERMISSION));
    manifest.permissions =
        Some(vec![NATIVE_EXECUTE_PERMISSION.into(), LONG_RUNNING_PERMISSION.into()]);
    assert!(validate_manifest(&manifest).is_ok());
    assert!(require_native_approval(&manifest, false).is_err());
    assert!(require_native_approval(&manifest, true).is_ok());

    manifest.bin.as_mut().unwrap().lifecycle.as_mut().unwrap().shutdown_deadline_ms = 20_000;
    manifest.bin.as_mut().unwrap().lifecycle.as_mut().unwrap().force_kill_after_ms = 10_000;
    assert!(validate_manifest(&manifest).is_err());

    manifest.bin.as_mut().unwrap().lifecycle.as_mut().unwrap().shutdown_deadline_ms = 30_000;
    manifest.bin.as_mut().unwrap().lifecycle.as_mut().unwrap().force_kill_after_ms = 60_001;
    assert!(validate_manifest(&manifest).is_err());
}

#[test]
fn workspace_permissions_validate_against_allowlist() {
    let mut m = manifest(None);
    m.permissions = Some(vec![WORKSPACE_READ_PERMISSION.into(), WORKSPACE_WRITE_PERMISSION.into()]);
    assert!(validate_manifest(&m).is_ok());

    m.permissions = Some(vec!["workspace.unknown".into()]);
    assert!(validate_manifest(&m).unwrap_err().contains("unknown workspace permission"));
}

#[test]
fn resolver_prefers_target_entry_and_rejects_escape() {
    let tmp = tempfile::tempdir().unwrap();
    let selected = tmp.path().join("bin").join("selected.exe");
    std::fs::create_dir_all(selected.parent().unwrap()).unwrap();
    std::fs::write(&selected, b"binary").unwrap();
    std::fs::write(tmp.path().join("legacy.exe"), b"legacy").unwrap();
    let mut entries = HashMap::new();
    entries.insert("windows-x86_64".into(), "bin/selected.exe".into());
    let bin = BinConfig {
        mode: "cli".into(),
        entry: Some("legacy.exe".into()),
        entries,
        lifecycle: None,
    };
    assert_eq!(
        resolve_binary(tmp.path(), &bin, HostTarget::WindowsX86_64).unwrap(),
        std::fs::canonicalize(selected).unwrap()
    );

    let escaping = BinConfig {
        mode: "cli".into(),
        entry: Some("../outside".into()),
        entries: HashMap::new(),
        lifecycle: None,
    };
    assert!(resolve_binary(tmp.path(), &escaping, HostTarget::WindowsX86_64).is_err());
}

#[test]
fn validate_accepts_known_category() {
    let mut manifest = minimal_manifest();
    manifest.category = Some("dev".into());
    assert!(validate_manifest(&manifest).is_ok());
}

#[test]
fn validate_rejects_unknown_category() {
    let mut manifest = minimal_manifest();
    manifest.category = Some("games".into());
    let err = validate_manifest(&manifest).unwrap_err();
    assert!(err.contains("unknown category"));
}

#[test]
fn validate_accepts_known_targets() {
    let mut manifest = minimal_manifest();
    manifest.targets = Some(vec!["macos-aarch64".into(), "linux-x86_64".into()]);
    assert!(validate_manifest(&manifest).is_ok());
}

#[test]
fn validate_rejects_unknown_target() {
    let mut manifest = minimal_manifest();
    manifest.targets = Some(vec!["macos-aarch64".into(), "windows-arm".into()]);
    let err = validate_manifest(&manifest).unwrap_err();
    assert!(err.contains("unknown host target"));
}

#[test]
fn is_compatible_none_targets_is_universal() {
    assert!(is_compatible(None, HostTarget::current()));
}

#[test]
fn is_compatible_matching_target() {
    let targets = vec!["macos-aarch64".to_string()];
    assert!(is_compatible(Some(&targets), Some(HostTarget::MacosAarch64)));
}

#[test]
fn is_compatible_mismatching_target() {
    let targets = vec!["linux-x86_64".to_string()];
    assert!(!is_compatible(Some(&targets), Some(HostTarget::MacosAarch64)));
}

#[test]
fn is_compatible_unknown_host_is_permissive() {
    let targets = vec!["linux-x86_64".to_string()];
    assert!(is_compatible(Some(&targets), None));
}
