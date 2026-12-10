use super::*;

// ---------------------------------------------------------------------------
// POST /api/themes — the write path.
//
// This revalidates rather than trusting the client, so most of these tests are
// about what it refuses.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn installing_a_theme_makes_it_readable() {
    let (_env, dir) = scratch_dir();

    let (status, body) = install(&theme_body("Dracula Soft"), Some("dracula-soft.json")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["id"], "dracula-soft");
    assert_eq!(body["name"], "Dracula Soft");

    let (_, files) = read_themes().await;
    assert_eq!(files.iter().map(|f| f.file.as_str()).collect::<Vec<_>>(), ["dracula-soft"]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn replacing_a_theme_overwrites_it() {
    let (_env, dir) = scratch_dir();
    install(&theme_body("First"), Some("nord.json")).await;
    install(&theme_body("Second"), Some("nord.json")).await;

    let (_, files) = read_themes().await;
    assert_eq!(files.len(), 1, "a re-install must replace, not duplicate");
    assert!(files[0].body.contains("Second"));

    let _ = std::fs::remove_dir_all(&dir);
}

/// The theme's own id wins over the filename, so a file can be renamed freely.
#[tokio::test]
async fn the_theme_id_wins_over_the_filename() {
    let (_env, dir) = scratch_dir();
    let body = body_with(&[
        ("id", quoted("nord")),
        ("name", quoted("Nord")),
        ("foreground", quoted("#ffffff")),
        ("background", quoted("#000000")),
        ("cursor", quoted("#ffffff")),
        ("ansi", palette_json()),
    ]);
    install(&body, Some("something-else.json")).await;

    let (_, files) = read_themes().await;
    assert_eq!(files.iter().map(|f| f.file.as_str()).collect::<Vec<_>>(), ["nord"]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn the_filename_is_used_when_the_theme_has_no_id() {
    let (_env, dir) = scratch_dir();
    let (status, body) = install(&theme_body("Anonymous"), Some("nord.json")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["id"], "nord");

    let _ = std::fs::remove_dir_all(&dir);
}

/// A client that posts without running the frontend validator, or a malicious
/// one, must not be able to write something the read path will later hand to a
/// browser as-is. The theme is rebuilt, not forwarded.
#[tokio::test]
async fn a_poisoned_theme_is_stored_without_the_poison() {
    let (_env, dir) = scratch_dir();

    let body = body_with(&[
        ("__proto__", "{\"polluted\":true}".to_string()),
        ("constructor", quoted("x")),
        ("prototype", quoted("y")),
        ("name", quoted("Poisoned")),
        ("foreground", quoted("#ffffff")),
        ("background", quoted("#000000")),
        ("cursor", quoted("#ffffff")),
        ("ansi", palette_json()),
    ]);
    let (status, _) = install(&body, Some("poisoned.json")).await;
    assert_eq!(status, StatusCode::OK);

    // The real assertion: the bytes on disk are clean, so every future reader
    // is safe regardless of how it parses them.
    let on_disk = stored("poisoned");
    assert!(!on_disk.contains("__proto__"), "stored theme still carries __proto__: {on_disk}");
    assert!(!on_disk.contains("constructor"));
    assert!(!on_disk.contains("prototype"));
    assert!(!on_disk.contains("polluted"));
    assert!(on_disk.contains("Poisoned"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn malformed_requests_are_refused_with_a_reason() {
    let (_env, dir) = scratch_dir();

    let color = |key: &'static str, value: &str| (key, quoted(value));
    let no_foreground = body_with(&[
        color("name", "x"),
        color("background", "#000000"),
        color("cursor", "#ffffff"),
        ("ansi", palette_json()),
    ]);
    let no_background = body_with(&[
        color("name", "x"),
        color("foreground", "#ffffff"),
        color("cursor", "#ffffff"),
        ("ansi", palette_json()),
    ]);
    let no_cursor = body_with(&[
        color("name", "x"),
        color("foreground", "#ffffff"),
        color("background", "#000000"),
        ("ansi", palette_json()),
    ]);
    let no_palette = body_with(&[
        color("name", "x"),
        color("foreground", "#ffffff"),
        color("background", "#000000"),
        color("cursor", "#ffffff"),
    ]);
    let short_palette = body_with(&[
        color("name", "x"),
        color("foreground", "#ffffff"),
        color("background", "#000000"),
        color("cursor", "#ffffff"),
        ("ansi", palette_json_n(15)),
    ]);
    let bad_hex = body_with(&[
        color("name", "x"),
        color("foreground", "#zzzzzz"),
        color("background", "#000000"),
        color("cursor", "#ffffff"),
        ("ansi", palette_json()),
    ]);

    for (body, expected) in [
        ("not json".to_string(), "invalid JSON"),
        ("[]".to_string(), "must be a JSON object"),
        ("{}".to_string(), "missing `foreground`"),
        (no_foreground, "missing `foreground`"),
        (no_background, "missing `background`"),
        (no_cursor, "missing `cursor`"),
        (no_palette, "missing `ansi`"),
        (short_palette, "exactly 16"),
        (bad_hex, "invalid `foreground`"),
    ] {
        let (status, json) = install(&body, Some("sample.json")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "body {body} should be refused");
        let error = json["error"]["message"].as_str().unwrap_or_default();
        assert!(error.contains(expected), "body {body}: expected {expected:?}, got {error:?}");
    }

    // Nothing was created: every one of these was refused before the write.
    assert!(std::fs::read_dir(&dir).map_or(true, |d| d.count() == 0));

    let _ = std::fs::remove_dir_all(&dir);
}

/// The id decides a filename, so a traversal must be unrepresentable rather
/// than merely unlikely. Every one of these is an id the client controls.
#[tokio::test]
async fn an_id_that_could_escape_the_directory_is_refused() {
    let (_env, dir) = scratch_dir();

    for id in ["../evil", "a/b", "a\\b", "dracula_soft", "..", "a", "nord-", "nord--soft", ".../x"]
    {
        let body = body_with(&[
            ("id", quoted(id)),
            ("name", quoted("Traversal")),
            ("foreground", quoted("#ffffff")),
            ("background", quoted("#000000")),
            ("cursor", quoted("#ffffff")),
            ("ansi", palette_json()),
        ]);
        let (status, json) = install(&body, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "id {id:?} should be refused");
        assert!(
            json["error"]["message"].as_str().unwrap_or_default().contains("invalid theme id"),
            "id {id:?} gave an unclear error: {json}"
        );
    }

    // Nothing was created anywhere, inside or outside the directory.
    assert!(std::fs::read_dir(&dir).map_or(true, |d| d.count() == 0));

    let _ = std::fs::remove_dir_all(&dir);
}

/// A filename carrying a directory component is *basename'd*, not rejected.
///
/// This is deliberate and load-bearing: a browser `<input type="file">` posts
/// `nord.json` as the name, but some platforms post a fake path
/// (`C:\fakepath\nord.json`). Rejecting any separator would break the real UI
/// for no gain — the basename cannot escape the directory, which is the
/// property that actually matters.
#[tokio::test]
async fn a_filename_with_a_directory_component_is_reduced_to_its_basename() {
    let (_env, dir) = scratch_dir();

    for (name, expected_id) in [
        ("../../etc/passwd.json", "passwd"),
        ("C:\\fakepath\\nord.json", "nord"),
        ("/tmp/dracula-soft.conf", "dracula-soft"),
    ] {
        let (status, body) = install(&theme_body("From A Path"), Some(name)).await;
        assert_eq!(status, StatusCode::OK, "{name} should install under its basename");
        assert_eq!(body["id"], expected_id, "{name}");
        // And it landed *inside* the directory, never beside it.
        assert!(themes_dir().join(format!("{expected_id}.json")).exists());
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn an_oversized_body_is_refused() {
    let (_env, dir) = scratch_dir();
    let body = theme_body(&"x".repeat(80 * 1024));
    let (status, json) = install(&body, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(json["error"]["message"].as_str().unwrap().contains("larger than"));

    let _ = std::fs::remove_dir_all(&dir);
}

/// A body that is not UTF-8 is refused rather than lossily converted.
#[tokio::test]
async fn a_non_utf8_body_is_refused() {
    let (_env, dir) = scratch_dir();
    let response = post_theme(
        Query(InstallQuery { file: None }),
        axum::body::Bytes::from(vec![0xff, 0xfe, 0x00]),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn removing_a_theme_deletes_it() {
    let (_env, dir) = scratch_dir();
    install(&theme_body("Nord"), Some("nord.json")).await;
    assert!(themes_dir().join("nord.json").exists());

    assert_eq!(uninstall("nord").await, StatusCode::OK);
    assert!(!themes_dir().join("nord.json").exists());

    let (_, files) = read_themes().await;
    assert!(files.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

/// An id names a theme, so removing it takes the hand-dropped `.conf` as well
/// as the installed `.json`.
#[tokio::test]
async fn removing_a_theme_takes_both_extensions() {
    let (_env, dir) = scratch_dir();
    write_theme_file(&dir, "nord.conf", &conf_body("Nord"));

    assert_eq!(uninstall("nord").await, StatusCode::OK);

    let (_, files) = read_themes().await;
    assert!(files.is_empty(), "the .conf should have gone with the id");

    let _ = std::fs::remove_dir_all(&dir);
}

/// Deleting is idempotent: the caller's intent is "this theme should not be
/// here", which is satisfied either way, and a retry must not fail.
#[tokio::test]
async fn removing_a_theme_that_is_not_installed_succeeds() {
    let (_env, _dir) = scratch_dir();
    assert_eq!(uninstall("nord").await, StatusCode::OK);
}

#[tokio::test]
async fn removing_refuses_an_id_that_could_escape_the_directory() {
    for id in ["..", "a/b", "dracula_soft"] {
        assert_eq!(uninstall(id).await, StatusCode::BAD_REQUEST, "id {id:?}");
    }
}

/// A failed install must leave the previous theme intact — the write goes to a
/// temporary file and is renamed into place only on success.
#[tokio::test]
async fn a_failed_install_leaves_the_previous_theme_intact() {
    let (_env, dir) = scratch_dir();
    install(&theme_body("Good"), Some("nord.json")).await;

    let (status, _) = install("{ this is not json", Some("nord.json")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    assert!(stored("nord").contains("Good"), "the good theme was damaged by a failed install");

    let _ = std::fs::remove_dir_all(&dir);
}

/// No temporary files are left behind for the read path to trip over.
#[tokio::test]
async fn a_temp_file_is_not_left_behind() {
    let (_env, dir) = scratch_dir();
    install(&theme_body("Nord"), Some("nord.json")).await;

    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|name| name.starts_with('.'))
        .collect();
    assert!(leftovers.is_empty(), "temporary files left behind: {leftovers:?}");

    let _ = std::fs::remove_dir_all(&dir);
}
