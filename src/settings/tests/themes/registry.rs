use super::*;

// ---------------------------------------------------------------------------
// The registry.
// ---------------------------------------------------------------------------

/// Shipping with the store switched off is the normal state, and must read as
/// "nothing to show" rather than as a failure.
#[tokio::test]
async fn a_registry_that_is_not_configured_is_reported_not_an_error() {
    let (_env, _dir) = scratch_dir();

    let (status, body) = read_registry().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["configured"], false);
    assert_eq!(body["themes"].as_array().unwrap().len(), 0);

    // Installing from it says why, rather than pretending the id was missing.
    assert_eq!(install_from_registry("nord").await, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_blank_registry_setting_counts_as_unconfigured() {
    let (_env, _dir) = scratch_dir();
    std::env::set_var("DINOTTY_THEMES_REGISTRY_URL", "   ");

    let (status, body) = read_registry().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["configured"], false);
}

/// An entry we would refuse to install is not offered — a button that cannot
/// work is worse than one that is not there.
#[tokio::test]
async fn a_configured_registry_lists_only_installable_entries() {
    let (_env, _dir) = scratch_dir();

    let index = r#"{"schema":1,"themes":[
        {"id":"nord","name":"Nord","version":"1.0.0","url":"https://example.com/nord.json"},
        {"id":"../evil","name":"Traversal","url":"https://example.com/evil.json"},
        {"id":"nord-2","name":"No URL","url":"file:///etc/passwd"}
    ]}"#
    .to_string();
    let (_server, url) = TestServer::registry_index(index).await;
    std::env::set_var("DINOTTY_THEMES_REGISTRY_URL", url);

    let (status, body) = read_registry().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["configured"], true);
    assert_eq!(body["url"], std::env::var("DINOTTY_THEMES_REGISTRY_URL").unwrap());

    let themes = body["themes"].as_array().unwrap();
    assert_eq!(themes.len(), 1, "got {themes:?}");
    assert_eq!(themes[0]["id"], "nord");
    assert_eq!(themes[0]["name"], "Nord");
    // The digest is the server's to check, so it is not the client's to see.
    assert!(themes[0].get("sha256").is_none());
}

#[tokio::test]
async fn installing_from_the_registry_writes_the_theme() {
    let (_env, dir) = scratch_dir();
    let (_server, url) = TestServer::registry_with(theme_body("Registry Nord"), "").await;
    std::env::set_var("DINOTTY_THEMES_REGISTRY_URL", url);

    assert_eq!(install_from_registry("nord").await, StatusCode::OK);
    assert!(stored("nord").contains("Registry Nord"));

    let _ = std::fs::remove_dir_all(&dir);
}

/// The digest is the only integrity guarantee between the registry and us, so
/// a mismatch refuses the install rather than warning — half a theme is worse
/// than none.
#[tokio::test]
async fn the_registry_digest_is_checked_when_given() {
    let (_env, dir) = scratch_dir();
    // A background no palette slot uses, so the assertion below can only be
    // satisfied by the *fetched* bytes having been written.
    let theme = body_with(&[
        ("name", quoted("Digested")),
        ("foreground", quoted("#ffffff")),
        ("background", quoted("#123456")),
        ("cursor", quoted("#ffffff")),
        ("ansi", palette_json()),
    ]);
    let good = sha256_of(theme.as_bytes());

    // A wrong digest is refused, and writes nothing.
    let (_bad_server, bad_url) =
        TestServer::registry_with(theme.clone(), &format!(",\"sha256\":\"{}\"", "0".repeat(64)))
            .await;
    std::env::set_var("DINOTTY_THEMES_REGISTRY_URL", bad_url);
    assert_eq!(install_from_registry("nord").await, StatusCode::BAD_REQUEST);
    assert!(!themes_dir().join("nord.json").exists(), "a mismatched install must write nothing");

    // The matching digest installs.
    let (_good_server, good_url) =
        TestServer::registry_with(theme, &format!(",\"sha256\":\"{good}\"")).await;
    std::env::set_var("DINOTTY_THEMES_REGISTRY_URL", good_url);
    assert_eq!(install_from_registry("nord").await, StatusCode::OK);
    assert!(stored("nord").contains("#123456"), "the fetched bytes should be what was written");

    let _ = std::fs::remove_dir_all(&dir);
}

/// The registry's `name` wins over the theme file's own.
///
/// The user picked *that entry* from a list that showed that name, so the card
/// they get has to match the card they clicked — a file whose internal name
/// disagrees must not silently rename it out from under them. (`id` behaves the
/// same way, for the same reason plus one more: it is the key the delete route
/// will later be handed.)
#[tokio::test]
async fn the_registry_name_wins_over_the_files_own() {
    let (_env, dir) = scratch_dir();
    let (_server, url) = TestServer::registry_with(theme_body("A Name Nobody Saw"), "").await;
    std::env::set_var("DINOTTY_THEMES_REGISTRY_URL", url);

    assert_eq!(install_from_registry("nord").await, StatusCode::OK);
    assert!(stored("nord").contains("Registry Nord"));
    assert!(!stored("nord").contains("A Name Nobody Saw"));

    let _ = std::fs::remove_dir_all(&dir);
}

/// A registry announcing a schema this build does not know is refused rather
/// than read hopefully — its entries might mean something else.
#[tokio::test]
async fn a_registry_announcing_another_schema_is_refused_not_guessed_at() {
    let (_env, _dir) = scratch_dir();

    let (_server, url) =
        TestServer::registry_index(r#"{"schema":2,"themes":[]}"#.to_string()).await;
    std::env::set_var("DINOTTY_THEMES_REGISTRY_URL", url);

    let (status, body) = read_registry().await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(body["error"]["message"].as_str().unwrap().contains("schema 2"), "got {body}");
}

#[tokio::test]
async fn an_unreachable_registry_is_reported() {
    let (_env, _dir) = scratch_dir();
    // Port 1 on loopback: nothing listens there, so the connection fails fast.
    std::env::set_var("DINOTTY_THEMES_REGISTRY_URL", "http://127.0.0.1:1/registry.json");

    let (status, body) = read_registry().await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(body["error"]["message"].is_string());
    assert_eq!(body["error"]["code"], "theme_registry_unavailable");
}

#[tokio::test]
async fn an_id_that_is_not_in_the_registry_is_a_404() {
    let (_env, _dir) = scratch_dir();
    let (_server, url) = TestServer::registry_with(theme_body("Nord"), "").await;
    std::env::set_var("DINOTTY_THEMES_REGISTRY_URL", url);

    assert_eq!(install_from_registry("absent").await, StatusCode::NOT_FOUND);
}

/// A traversal must be refused before the registry is even consulted.
#[tokio::test]
async fn installing_refuses_an_id_that_could_escape_the_directory() {
    let (_env, _dir) = scratch_dir();
    let (_server, url) = TestServer::registry_with(theme_body("Nord"), "").await;
    std::env::set_var("DINOTTY_THEMES_REGISTRY_URL", url);

    assert_eq!(install_from_registry("..").await, StatusCode::BAD_REQUEST);
}
