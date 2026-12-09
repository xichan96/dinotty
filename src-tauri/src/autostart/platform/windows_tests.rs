use super::*;

#[test]
fn windows_command_round_trips_spaces_and_unicode() {
    let path = PathBuf::from(r"C:\Program Files\恐龙\dinotty.exe");
    let command = format_windows_command(&path).unwrap();
    assert_eq!(parse_windows_command(&command).unwrap(), path);
    assert!(parse_windows_command(r#""C:\dinotty.exe" --background extra"#).is_err());
}
