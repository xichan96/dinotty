use super::*;

fn temp_dir() -> PathBuf {
    tempfile::tempdir().unwrap().keep()
}

fn bundle_file(relative: &str) -> &'static [u8] {
    SKILL_FILES
        .iter()
        .find(|(path, _)| *path == relative)
        .map_or_else(|| panic!("{relative} is not embedded"), |(_, bytes)| *bytes)
}

#[test]
fn the_bundle_contains_the_skill_router() {
    assert!(SKILL_FILES.iter().any(|(path, _)| *path == "SKILL.md"));
    assert!(SKILL_FILES.iter().any(|(path, _)| *path == "references/cli.md"));
}

#[test]
fn missing_directory_reports_missing() {
    let dir = temp_dir().join("dinotty");
    assert_eq!(state_of(&dir), SkillState::Missing);
}

#[test]
fn install_writes_every_file_and_is_idempotent() {
    let dir = temp_dir().join("dinotty");
    assert_eq!(install_to(&dir, false).unwrap(), SkillState::Current);
    for (relative, bytes) in SKILL_FILES {
        assert_eq!(std::fs::read(dir.join(relative)).unwrap(), *bytes);
    }
    assert!(dir.join(MANIFEST_NAME).is_file());
    assert_eq!(state_of(&dir), SkillState::Current);
    assert_eq!(install_to(&dir, false).unwrap(), SkillState::Current);
}

#[test]
fn a_modified_file_requires_force() {
    let dir = temp_dir().join("dinotty");
    install_to(&dir, false).unwrap();
    std::fs::write(dir.join("SKILL.md"), b"locally changed").unwrap();

    assert_eq!(state_of(&dir), SkillState::Modified);
    assert!(install_to(&dir, false).is_err());
    assert_eq!(install_to(&dir, true).unwrap(), SkillState::Current);
    assert_eq!(std::fs::read(dir.join("SKILL.md")).unwrap(), bundle_file("SKILL.md"));
}

#[test]
fn a_managed_older_version_is_reported_as_update() {
    let dir = temp_dir().join("dinotty");
    install_to(&dir, false).unwrap();

    let old = b"an older skill body";
    std::fs::write(dir.join("SKILL.md"), old).unwrap();
    let mut manifest: Manifest =
        serde_json::from_slice(&std::fs::read(dir.join(MANIFEST_NAME)).unwrap()).unwrap();
    manifest.files.insert("SKILL.md".into(), digest_bytes(old));
    std::fs::write(dir.join(MANIFEST_NAME), serde_json::to_vec(&manifest).unwrap()).unwrap();

    assert_eq!(state_of(&dir), SkillState::Update);
    assert_eq!(install_to(&dir, false).unwrap(), SkillState::Current);
    assert_eq!(std::fs::read(dir.join("SKILL.md")).unwrap(), bundle_file("SKILL.md"));
}

#[test]
fn stale_managed_files_are_removed_but_user_files_are_kept() {
    let dir = temp_dir().join("dinotty");
    install_to(&dir, false).unwrap();

    let stale = b"old reference";
    std::fs::write(dir.join("references/old.md"), stale).unwrap();
    let user_file = b"my notes";
    std::fs::write(dir.join("notes.md"), user_file).unwrap();

    let mut manifest: Manifest =
        serde_json::from_slice(&std::fs::read(dir.join(MANIFEST_NAME)).unwrap()).unwrap();
    manifest.files.insert("references/old.md".into(), digest_bytes(stale));
    std::fs::write(dir.join(MANIFEST_NAME), serde_json::to_vec(&manifest).unwrap()).unwrap();

    install_to(&dir, false).unwrap();
    assert!(!dir.join("references/old.md").exists());
    assert!(dir.join("notes.md").is_file());
}

#[test]
fn target_resolution_is_agent_neutral_and_validated() {
    let portable = resolve_targets(&[], None).unwrap();
    assert_eq!(portable.len(), 1);
    assert_eq!(portable[0].0, "agents");
    assert!(portable[0].1.ends_with(".agents/skills/dinotty"));

    let claude = resolve_targets(&["claude".into()], None).unwrap();
    assert_eq!(claude[0].0, "claude");

    assert!(resolve_targets(&["unknown".into()], None).is_err());
    assert!(resolve_targets(&["claude".into()], Some(Path::new("relative"))).is_err());
    let absolute = temp_dir().join("skill");
    assert!(resolve_targets(&["claude".into()], Some(&absolute)).is_err());
}

#[test]
fn manifest_relative_paths_must_stay_inside_the_skill_directory() {
    assert!(is_safe_relative("SKILL.md"));
    assert!(is_safe_relative("references/cli.md"));
    assert!(!is_safe_relative(""));
    assert!(!is_safe_relative("../outside"));
    assert!(!is_safe_relative("/absolute"));
    assert!(!is_safe_relative("references/../../outside"));
}

#[test]
fn digests_are_stable_and_differ_between_inputs() {
    assert_eq!(digest_bytes(b"abc"), digest_bytes(b"abc"));
    assert_ne!(digest_bytes(b"abc"), digest_bytes(b"abd"));
}

#[cfg(unix)]
#[test]
fn refuses_to_write_through_a_symlinked_directory() {
    let root = temp_dir();
    let real = root.join("real");
    std::fs::create_dir_all(&real).unwrap();
    std::fs::write(real.join("SKILL.md"), b"checkout copy").unwrap();
    let link = root.join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    assert!(install_to(&link, true).is_err());
    assert_eq!(std::fs::read(real.join("SKILL.md")).unwrap(), b"checkout copy");
}

#[cfg(unix)]
#[test]
fn installed_scripts_are_executable() {
    let dir = temp_dir().join("dinotty");
    install_to(&dir, false).unwrap();
    let mode = std::fs::metadata(dir.join("scripts/watch_prs.sh")).unwrap().permissions().mode();
    assert_ne!(mode & 0o111, 0, "watch_prs.sh should be executable");
}
