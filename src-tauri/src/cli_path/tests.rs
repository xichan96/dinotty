use super::*;

#[test]
fn append_path_entry_handles_empty_and_existing_values() {
    let entry = Path::new("C:\\Tools\\Dinotty");
    assert_eq!(append_path_entry("", entry, ';', true), "C:\\Tools\\Dinotty");
    assert_eq!(
        append_path_entry("C:\\Windows", entry, ';', true),
        "C:\\Windows;C:\\Tools\\Dinotty"
    );
    assert_eq!(
        append_path_entry("C:\\Windows;c:\\tools\\dinotty\\", entry, ';', true),
        "C:\\Windows;c:\\tools\\dinotty\\"
    );
}

#[test]
fn append_path_entry_respects_case_sensitivity() {
    let entry = Path::new("/opt/homebrew/bin");
    assert_eq!(append_path_entry("/usr/bin", entry, ':', false), "/usr/bin:/opt/homebrew/bin");
}

#[test]
fn remove_path_entry_drops_only_the_matching_entry() {
    let entry = Path::new("C:\\Tools\\Dinotty");
    assert_eq!(
        remove_path_entry("C:\\Windows;\"C:\\Tools\\Dinotty\";C:\\Other", entry, ';', true),
        "C:\\Windows;C:\\Other"
    );
    assert_eq!(
        remove_path_entry("C:\\Windows;C:\\Tools\\Dinotty.old", entry, ';', true),
        "C:\\Windows;C:\\Tools\\Dinotty.old"
    );
}

#[test]
fn path_entries_trim_quotes_and_trailing_separators() {
    assert!(path_contains(
        "\"C:\\Tools\\Dinotty\\\\\";C:\\Other",
        Path::new("c:\\tools\\dinotty"),
        ';',
        true
    ));
}

#[test]
fn drive_root_separator_is_preserved() {
    assert_eq!(normalize_path_entry("\"C:\\\\\"", true), "c:\\");
}

#[test]
fn find_command_returns_the_first_executable_match() {
    let temp = tempfile::tempdir().unwrap();
    let cli = temp.path().join("bundled").join(CLI_FILE_NAME);
    let other_dir = temp.path().join("other");
    std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
    std::fs::create_dir_all(&other_dir).unwrap();
    std::fs::write(&cli, b"cli").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let cli_copy = other_dir.join(CLI_FILE_NAME);
    std::fs::write(&cli_copy, b"other").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&cli_copy, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let lookup = find_command(&[other_dir.clone(), cli.parent().unwrap().to_path_buf()], &cli);
    assert_eq!(lookup, Some((cli_copy, CommandMatch::Other)));
}

#[cfg(unix)]
#[test]
fn find_command_skips_non_executable_files_on_unix() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().to_path_buf();
    let cli = temp.path().join("bundled").join(CLI_FILE_NAME);
    std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
    std::fs::write(&cli, b"cli").unwrap();
    std::fs::write(dir.join(CLI_FILE_NAME), b"not executable").unwrap();

    assert_eq!(find_command(&[dir], &cli), None);
}

#[test]
fn normalize_does_not_strip_windows_drive_roots() {
    assert_eq!(normalize_path_entry("C:\\Users\\me\\", true), "c:\\users\\me");
    assert_eq!(normalize_path_entry("C:\\", true), "c:\\");
}
