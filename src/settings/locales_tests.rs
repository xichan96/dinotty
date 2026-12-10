use super::*;

#[test]
fn accepts_ordinary_tags() {
    for tag in ["en", "zh", "ja", "zh-Hant-TW", "pt-BR", "es-419"] {
        assert!(is_valid_tag(tag), "{tag} should be valid");
    }
}

#[test]
fn rejects_tags_that_could_escape_the_directory() {
    for tag in [
        "",
        "a",
        "en-",
        "-en",
        "en--US",
        "../etc/passwd",
        "en/US",
        "en\\US",
        "en_US",
        "../..",
        "..",
    ] {
        assert!(!is_valid_tag(tag), "{tag} should be rejected");
    }
    assert!(!is_valid_tag(&"x".repeat(36)));
}

/// Only a pack URL we would actually dial survives the listing filter. The
/// private-address half needs DNS and is checked in `fetch_locale`.
#[test]
fn listing_keeps_only_http_urls_with_a_host() {
    for url in ["https://example.com/ja.json", "http://127.0.0.1:8080/ja.json"] {
        assert!(is_http_url(url), "{url} should survive the listing filter");
    }
    for url in ["", "ja.json", "file:///etc/passwd", "data:text/json,{}", "https://"] {
        assert!(!is_http_url(url), "{url} should not survive the listing filter");
    }
}

/// The endpoint tests live in `src/settings/tests/locales.rs`; these are
/// here because they reach into private helpers, and because the two that
/// need a socket need it *without* the private-address guard — the guard is
/// what stops the handler itself from ever talking to a loopback stand-in.
mod fetch {
    use super::*;

    fn entry(url: &str, sha256: Option<&str>) -> RegistryPack {
        RegistryPack {
            tag: "ja".to_string(),
            name: "日本語".to_string(),
            version: None,
            min_app_version: None,
            url: url.to_string(),
            sha256: sha256.map(str::to_string),
        }
    }

    async fn body_of(response: Response) -> (StatusCode, serde_json::Value) {
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
    }

    /// Serve one body, so `read_capped` is exercised against a real
    /// response rather than a struct we invented.
    async fn serve(body: Vec<u8>) -> (String, tokio::task::JoinHandle<()>) {
        use axum::routing::get;
        let app = axum::Router::new().route(
            "/pack.json",
            get(move || {
                let body = body.clone();
                async move { body }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            // A client that stops reading mid-body (which is the point of
            // the cap) turns into an error here; that is expected, so it is
            // discarded rather than unwrapped into a panic.
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}/pack.json"), task)
    }

    #[tokio::test]
    async fn read_capped_stops_the_transfer_at_the_cap() {
        let (url, task) = serve(vec![b'x'; 4096]).await;
        let resp = reqwest::get(&url).await.unwrap();

        assert!(matches!(read_capped(resp, 1024).await, Err(FetchError::TooLarge)));

        task.abort();
    }

    #[tokio::test]
    async fn read_capped_returns_a_body_that_fits() {
        let (url, task) = serve(b"{\"tag\":\"ja\"}".to_vec()).await;
        let resp = reqwest::get(&url).await.unwrap();

        let body = read_capped(resp, 1024).await.ok().unwrap();
        assert_eq!(body, b"{\"tag\":\"ja\"}");

        task.abort();
    }

    #[tokio::test]
    async fn a_matching_hash_installs_the_pack() {
        let env = crate::test_support::EnvGuard::new(&["DINOTTY_CONFIG_SUFFIX"]);
        std::env::set_var("DINOTTY_CONFIG_SUFFIX", "-locales-fetch-unit-tests");
        let _ = std::fs::remove_dir_all(locales_dir());

        let bytes = r#"{"tag":"ja","messages":{"app.settings":"設定"}}"#.as_bytes().to_vec();
        let digest = sha256_hex(&bytes);

        let (status, body) =
            body_of(finish_fetch(&bytes, &entry("https://x/ja.json", Some(&digest)))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["tag"], "ja");
        assert!(locales_dir().join("ja.json").exists());

        let _ = std::fs::remove_dir_all(locales_dir());
        drop(env);
    }

    /// The check that makes `sha256` worth publishing. Note the direction:
    /// the *file* is rejected, so nothing reached the directory.
    #[tokio::test]
    async fn a_mismatched_hash_is_refused_and_writes_nothing() {
        let env = crate::test_support::EnvGuard::new(&["DINOTTY_CONFIG_SUFFIX"]);
        std::env::set_var("DINOTTY_CONFIG_SUFFIX", "-locales-fetch-unit-tests");
        let _ = std::fs::remove_dir_all(locales_dir());

        let bytes = r#"{"tag":"ja","messages":{"app.settings":"設定"}}"#.as_bytes().to_vec();
        // The hash of some *other* file.
        let wrong = sha256_hex(b"a different pack");

        let (status, body) =
            body_of(finish_fetch(&bytes, &entry("https://x/ja.json", Some(&wrong)))).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        let error = body["error"]["message"].as_str().unwrap();
        assert!(error.contains("sha256 mismatch"), "unclear refusal: {error}");
        assert!(!locales_dir().join("ja.json").exists(), "a rejected pack was written");

        let _ = std::fs::remove_dir_all(locales_dir());
        drop(env);
    }

    #[tokio::test]
    async fn a_hash_that_is_not_a_hash_is_refused_before_the_comparison() {
        let env = crate::test_support::EnvGuard::new(&["DINOTTY_CONFIG_SUFFIX"]);
        std::env::set_var("DINOTTY_CONFIG_SUFFIX", "-locales-fetch-unit-tests");

        for bad in ["", "abc", &"z".repeat(64), &"a".repeat(63)] {
            let (status, body) =
                body_of(finish_fetch(b"{}", &entry("https://x/ja.json", Some(bad)))).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "sha256 {bad:?} should be refused");
            assert!(body["error"]["message"].as_str().unwrap().contains("invalid sha256"));
        }

        drop(env);
    }

    /// An absent hash is not a failure: the field is optional in the format.
    #[tokio::test]
    async fn no_hash_means_no_check() {
        let env = crate::test_support::EnvGuard::new(&["DINOTTY_CONFIG_SUFFIX"]);
        std::env::set_var("DINOTTY_CONFIG_SUFFIX", "-locales-fetch-unit-tests");
        let _ = std::fs::remove_dir_all(locales_dir());

        let bytes = r#"{"tag":"ja","messages":{"app.settings":"設定"}}"#.as_bytes().to_vec();
        let (status, _) = body_of(finish_fetch(&bytes, &entry("https://x/ja.json", None))).await;
        assert_eq!(status, StatusCode::OK);

        let _ = std::fs::remove_dir_all(locales_dir());
        drop(env);
    }

    /// A fetched pack is not trusted more than an uploaded one.
    #[tokio::test]
    async fn a_fetched_pack_goes_through_the_same_sanitiser() {
        let env = crate::test_support::EnvGuard::new(&["DINOTTY_CONFIG_SUFFIX"]);
        std::env::set_var("DINOTTY_CONFIG_SUFFIX", "-locales-fetch-unit-tests");
        let _ = std::fs::remove_dir_all(locales_dir());

        let bytes =
            r#"{"tag":"ja","messages":{"__proto__":"x","constructor":"y","app.settings":"設定"}}"#
                .as_bytes()
                .to_vec();
        let (status, _) = body_of(finish_fetch(&bytes, &entry("https://x/ja.json", None))).await;
        assert_eq!(status, StatusCode::OK);

        let on_disk = std::fs::read_to_string(locales_dir().join("ja.json")).unwrap();
        assert!(!on_disk.contains("__proto__"), "the fetched pack skipped the rewrite");
        assert!(!on_disk.contains("constructor"));
        assert!(on_disk.contains("app.settings"));

        let _ = std::fs::remove_dir_all(locales_dir());
        drop(env);
    }

    #[tokio::test]
    async fn a_pack_that_is_not_utf8_is_refused() {
        let (status, body) =
            body_of(finish_fetch(&[0xff, 0xfe, 0xfd], &entry("https://x/ja.json", None))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body["error"]["message"].as_str().unwrap().contains("UTF-8"));
    }

    /// The guard is the reason a client cannot aim this server at its own
    /// network, so it is asserted rather than assumed.
    #[tokio::test]
    async fn fetch_refuses_a_pack_url_on_a_private_address() {
        for url in ["http://127.0.0.1:9/ja.json", "http://192.168.1.1/ja.json"] {
            let (status, body) = body_of(fetch_locale(axum::Json(entry(url, None))).await).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{url} should not be dialled");
            assert!(body["error"]["message"].as_str().unwrap().contains("private"));
        }
    }

    /// A host that does not resolve is a broken registry entry, not an
    /// attack. Collapsing the two into one message sends the reader looking
    /// for a firewall that is not involved.
    #[tokio::test]
    async fn fetch_reports_an_unresolvable_host_as_a_gateway_problem() {
        let (status, body) = body_of(
            fetch_locale(axum::Json(entry("https://no-such-host.invalid/ja.json", None))).await,
        )
        .await;

        assert_eq!(status, StatusCode::BAD_GATEWAY);
        let error = body["error"]["message"].as_str().unwrap();
        assert!(error.contains("resolve"), "unclear refusal: {error}");
        assert!(!error.contains("private"), "a DNS failure was reported as SSRF: {error}");
    }

    #[tokio::test]
    async fn fetch_refuses_a_url_that_is_not_http() {
        for (url, expected) in [
            ("file:///etc/passwd", "http"),
            ("not a url", "invalid pack url"),
            ("", "invalid pack url"),
        ] {
            let (status, body) = body_of(fetch_locale(axum::Json(entry(url, None))).await).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{url} should be refused");
            assert!(
                body["error"]["message"].as_str().unwrap().contains(expected),
                "{url} gave: {body}"
            );
        }
    }

    #[tokio::test]
    async fn fetch_refuses_an_entry_whose_tag_could_escape_the_directory() {
        for tag in ["../evil", "a/b", "en_US", ""] {
            let mut pack = entry("https://example.com/ja.json", None);
            pack.tag = tag.to_string();
            let (status, _) = body_of(fetch_locale(axum::Json(pack)).await).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "tag {tag:?} should be refused");
        }
    }
}

#[test]
fn sha256_hex_matches_the_known_digest_of_the_empty_string() {
    // A fixed vector, so this cannot drift with an implementation change.
    assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(sha256_hex(b"").len(), 64);
}

/// Unconfigured is the shipping default, so it has to read as "absent"
/// rather than as a hostname we then try to dial.
#[test]
fn an_unset_or_placeholder_registry_reads_as_unconfigured() {
    let env = crate::test_support::EnvGuard::new(&["DINOTTY_LOCALES_REGISTRY_URL"]);

    std::env::remove_var("DINOTTY_LOCALES_REGISTRY_URL");
    assert_eq!(registry_url(), None, "unset must mean unconfigured");

    std::env::set_var("DINOTTY_LOCALES_REGISTRY_URL", "");
    assert_eq!(registry_url(), None, "empty must mean unconfigured");

    std::env::set_var("DINOTTY_LOCALES_REGISTRY_URL", DEFAULT_REGISTRY_URL);
    assert_eq!(registry_url(), None, "the shipped placeholder must mean unconfigured");

    std::env::set_var("DINOTTY_LOCALES_REGISTRY_URL", "  https://packs.example/reg.json  ");
    assert_eq!(registry_url().as_deref(), Some("https://packs.example/reg.json"));

    drop(env);
}
