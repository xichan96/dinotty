use super::*;

#[test]
fn desktop_exec_round_trips_reserved_characters_without_a_shell() {
    let path = if cfg!(target_os = "windows") {
        PathBuf::from(r"C:\Dinotty Files\tick` dollar$ percent% back\slash.exe")
    } else {
        PathBuf::from(r"/opt/Dinotty Files/tick` dollar$ percent% back\slash")
    };
    let encoded = encode_desktop_exec(&path).unwrap();
    assert_eq!(decode_desktop_exec(&encoded).unwrap(), path);
    assert!(decode_desktop_exec("\"/tmp/app\" --background %f").is_err());
}

#[test]
fn status_model_keeps_disable_independent_from_current_package() {
    let capability = Capability {
        package_kind: AutostartPackageKind::Unknown,
        candidate: None,
        target_eligible: false,
        support_reason: Some(AutostartSupportReason::UnsupportedPackage),
        warnings: Vec::new(),
    };
    let status = status_from_registration(
        capability,
        NativeRegistration::Managed(PathBuf::from(if cfg!(target_os = "windows") {
            r"C:\old\dinotty.exe"
        } else {
            "/old/dinotty"
        })),
    );
    assert_eq!(status.state, AutostartState::OnDifferentPath);
    assert!(!status.can_enable);
    assert!(status.can_disable);
}

#[test]
fn registration_states_protect_malformed_entries() {
    let current = PathBuf::from(if cfg!(target_os = "windows") {
        r"C:\Dinotty\dinotty.exe"
    } else {
        "/opt/dinotty"
    });
    let capability = || Capability {
        package_kind: if cfg!(target_os = "windows") {
            AutostartPackageKind::WindowsDesktop
        } else {
            AutostartPackageKind::Unknown
        },
        candidate: Some(AutostartTarget {
            package_kind: AutostartPackageKind::Unknown,
            executable: current.clone(),
        }),
        target_eligible: true,
        support_reason: None,
        warnings: Vec::new(),
    };

    let off = status_from_registration(capability(), NativeRegistration::Missing);
    assert_eq!(off.state, AutostartState::Off);
    assert!(off.can_enable);
    assert!(!off.can_disable);

    let on = status_from_registration(capability(), NativeRegistration::Managed(current.clone()));
    assert_eq!(on.state, AutostartState::OnCurrent);
    assert!(on.can_enable);
    assert!(on.can_disable);

    let malformed = status_from_registration(capability(), NativeRegistration::Malformed);
    assert_eq!(malformed.state, AutostartState::Error);
    assert_eq!(malformed.state_error, Some(AutostartStateError::RegistrationMalformed));
    assert!(!malformed.can_enable);
    assert!(!malformed.can_disable);
}

#[test]
fn nsis_template_does_not_unconditionally_delete_the_run_value() {
    let template = include_str!("../windows/installer.nsi");
    assert!(template.contains("{{#if installer_hooks}}"));
    assert!(template.contains("$UpdateMode"));
    assert!(!template.contains(
        "DeleteRegValue HKCU \"Software\\Microsoft\\Windows\\CurrentVersion\\Run\" \"${PRODUCTNAME}\""
    ));

    let hook = include_str!("../windows/hooks.nsh");
    assert!(hook.contains("NSIS_HOOK_PREUNINSTALL"));
    assert!(hook.contains("RegQueryValueExW"));
    assert!(hook.contains("$UpdateMode <> 1"));
    assert!(hook.contains("REG_SZ"));
}
