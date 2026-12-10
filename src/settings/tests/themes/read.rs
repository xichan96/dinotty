use super::*;

// ---------------------------------------------------------------------------
// GET /api/themes — the read path.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn missing_directory_is_an_empty_list_not_an_error() {
    let (_env, _dir) = scratch_dir();
    // No themes installed is the normal first-run state, not a failure.
    let (status, files) = read_themes().await;
    assert_eq!(status, StatusCode::OK);
    assert!(files.is_empty());
}

#[tokio::test]
async fn reads_every_theme_in_a_deterministic_order() {
    let (_env, dir) = scratch_dir();
    // Written out of order so the assertion below is about sorting, not luck.
    write_theme_file(&dir, "nord.json", &theme_body("Nord"));
    write_theme_file(&dir, "dracula-soft.json", &theme_body("Dracula Soft"));

    let (status, files) = read_themes().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(files.iter().map(|f| f.file.as_str()).collect::<Vec<_>>(), ["dracula-soft", "nord"]);
    assert!(files[0].body.contains("Dracula Soft"));

    let _ = std::fs::remove_dir_all(&dir);
}

/// `.conf` is what this app's own "Export theme" writes, so a user who exports
/// a theme and drops it back into the directory must see it listed.
#[tokio::test]
async fn reads_ghostty_conf_files_too() {
    let (_env, dir) = scratch_dir();
    write_theme_file(&dir, "my-theme.conf", &conf_body("My Ghostty Theme"));

    let (status, files) = read_themes().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(files.iter().map(|f| f.file.as_str()).collect::<Vec<_>>(), ["my-theme"]);
    // Handed over verbatim: the frontend sniffs the format, the server does not.
    assert!(files[0].body.contains("# name = My Ghostty Theme"));

    let _ = std::fs::remove_dir_all(&dir);
}

/// An id names a theme, not a file, so two files claiming one id must not
/// produce two entries — and the installed `.json` wins over a dropped `.conf`.
#[tokio::test]
async fn one_id_yields_one_theme_preferring_json() {
    let (_env, dir) = scratch_dir();
    write_theme_file(&dir, "nord.conf", &conf_body("From Conf"));
    write_theme_file(&dir, "nord.json", &theme_body("From Json"));

    let (_, files) = read_themes().await;
    assert_eq!(files.len(), 1, "both extensions must collapse to one theme");
    assert!(files[0].body.contains("From Json"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn skips_names_that_are_not_valid_ids() {
    let (_env, dir) = scratch_dir();
    // The filename stem becomes a path component, so anything that is not a
    // plausible id is skipped before the path is touched.
    write_theme_file(&dir, "dracula_soft.json", &theme_body("Underscore"));
    write_theme_file(&dir, "bad name.json", &theme_body("Space"));
    write_theme_file(&dir, "nord.json", &theme_body("Nord"));

    let (_, files) = read_themes().await;
    assert_eq!(files.iter().map(|f| f.file.as_str()).collect::<Vec<_>>(), ["nord"]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn skips_files_that_are_not_themes() {
    let (_env, dir) = scratch_dir();
    write_theme_file(&dir, "README.md", "not a theme");
    write_theme_file(&dir, "nord.txt", "not a theme");
    write_theme_file(&dir, "nord.json", &theme_body("Nord"));

    let (_, files) = read_themes().await;
    assert_eq!(files.iter().map(|f| f.file.as_str()).collect::<Vec<_>>(), ["nord"]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn skips_directories_even_when_named_like_a_theme() {
    let (_env, dir) = scratch_dir();
    write_theme_file(&dir, "nord.json", &theme_body("Nord"));
    std::fs::create_dir_all(dir.join("dracula.json")).unwrap();

    let (_, files) = read_themes().await;
    assert_eq!(files.iter().map(|f| f.file.as_str()).collect::<Vec<_>>(), ["nord"]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn skips_an_oversized_theme_without_failing_the_request() {
    let (_env, dir) = scratch_dir();
    // One bad file must not hide the themes that are fine.
    write_theme_file(&dir, "huge.json", &"x".repeat(80 * 1024));
    write_theme_file(&dir, "nord.json", &theme_body("Nord"));

    let (status, files) = read_themes().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(files.iter().map(|f| f.file.as_str()).collect::<Vec<_>>(), ["nord"]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn returns_invalid_json_verbatim_for_the_frontend_to_reject() {
    let (_env, dir) = scratch_dir();
    // Validation lives in one place (the frontend). The route reads bytes, it
    // does not judge their contents — which is what lets a `.conf` through.
    write_theme_file(&dir, "nord.json", "{ this is not json");

    let (status, files) = read_themes().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].body, "{ this is not json");

    let _ = std::fs::remove_dir_all(&dir);
}
