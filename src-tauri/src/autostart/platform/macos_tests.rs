use super::*;

fn target(path: PathBuf) -> AutostartTarget {
    AutostartTarget { package_kind: AutostartPackageKind::MacosInstalledApp, executable: path }
}

#[test]
fn launch_agent_round_trips_xml_characters_and_rejects_unknown_keys() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(PLIST_NAME);
    let backend = MacosBackend { path: path.clone() };
    let executable = directory.path().join("Dino & <Terminal>.app/Contents/MacOS/dinotty");
    backend.enable(&target(executable.clone())).unwrap();
    assert!(matches!(
        backend.read().unwrap(),
        NativeRegistration::Managed(registered) if registered == executable
    ));

    let mut value = Value::from_file(&path).unwrap().into_dictionary().unwrap();
    value.insert("Unexpected".into(), Value::Boolean(true));
    Value::Dictionary(value).to_file_binary(&path).unwrap();
    assert!(matches!(backend.read().unwrap(), NativeRegistration::Malformed));
}
