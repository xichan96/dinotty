use super::*;

#[test]
fn desktop_file_round_trips_special_paths_and_rejects_extra_fields() {
    let directory = tempfile::tempdir().unwrap();
    let registration = directory.path().join(DESKTOP_NAME);
    let backend = LinuxBackend { path: registration.clone() };
    let executable = directory.path().join("Dino ` $ % \\ terminal.AppImage");
    let target = AutostartTarget {
        package_kind: AutostartPackageKind::LinuxAppImage,
        executable: executable.clone(),
    };
    backend.enable(&target).unwrap();
    assert!(matches!(
        backend.read().unwrap(),
        NativeRegistration::Managed(registered) if registered == executable
    ));

    let mut contents = std::fs::read_to_string(&registration).unwrap();
    contents.push_str("Unexpected=true\n");
    std::fs::write(&registration, contents).unwrap();
    assert!(matches!(backend.read().unwrap(), NativeRegistration::Malformed));
}
