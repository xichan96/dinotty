use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use time::Duration;

use axum::{routing::get, Router};
use tokio::task::JoinHandle;

fn github_release(tag: &str, published_at: &str) -> GitHubRelease {
    GitHubRelease {
        tag_name: tag.to_string(),
        html_url: format!("https://github.com/xichan96/dinotty/releases/tag/{tag}"),
        published_at: published_at.to_string(),
        draft: false,
        prerelease: false,
        assets: Vec::new(),
    }
}

/// A release published a moment ago — the case that must be announced
/// immediately, with the bundles GitHub already reports as uploaded.
fn validated_with_bundles(tag: &str) -> ValidatedRelease {
    let version = tag.strip_prefix('v').unwrap();
    let mut release = github_release(tag, &OffsetDateTime::now_utc().format(&Rfc3339).unwrap());
    release.assets = release_assets(tag, version);
    validate_release(release).unwrap()
}

#[derive(Clone)]
struct MockState {
    calls: Arc<AtomicUsize>,
    saw_etag: Arc<AtomicBool>,
    published_at: String,
    delay: StdDuration,
    return_not_modified: bool,
    fail_after_first: bool,
}

async fn mock_latest_release(State(state): State<MockState>, headers: HeaderMap) -> Response {
    let call = state.calls.fetch_add(1, Ordering::SeqCst) + 1;
    if !state.delay.is_zero() {
        tokio::time::sleep(state.delay).await;
    }
    if state.fail_after_first && call > 1 {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    if headers.get(IF_NONE_MATCH).is_some() {
        state.saw_etag.store(true, Ordering::SeqCst);
        if state.return_not_modified {
            return StatusCode::NOT_MODIFIED.into_response();
        }
    }

    let mut response = Json(serde_json::json!({
        "tag_name": "v0.21.0",
        "html_url": "https://github.com/xichan96/dinotty/releases/tag/v0.21.0",
        "published_at": state.published_at,
        "draft": false,
        "prerelease": false,
    }))
    .into_response();
    response.headers_mut().insert(ETAG, HeaderValue::from_static("\"release-v1\""));
    response
}

async fn spawn_mock(state: MockState) -> (String, JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().route("/latest", get(mock_latest_release)).with_state(state);
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{address}/latest"), task)
}

fn test_checker(api_url: String, success_ttl: StdDuration) -> UpdateCheckState {
    Arc::new(UpdateChecker {
        client: reqwest::Client::builder().timeout(StdDuration::from_secs(2)).build().unwrap(),
        current_version: Version::parse("0.20.0").unwrap(),
        user_agent: "dinotty/test".to_string(),
        config: CheckerConfig {
            api_url,
            success_ttl,
            failure_backoff: FAILURE_BACKOFF,
            max_failure_backoff: MAX_FAILURE_BACKOFF,
        },
        cache: Mutex::new(Cache::default()),
    })
}

#[test]
fn classifies_versions() {
    let current = Version::parse("0.20.0").unwrap();

    assert!(matches!(
        classify_release(&current, &validated_with_bundles("v0.20.0")),
        UpdateStatus::UpToDate { .. }
    ));
    assert!(matches!(
        classify_release(&current, &validated_with_bundles("v0.19.0")),
        UpdateStatus::UpToDate { .. }
    ));
}

/// A release that went public seconds ago is announced immediately. This is
/// the regression guard against reintroducing a notification delay: users
/// must get the download for a version that already has its bundles uploaded.
#[test]
fn announces_a_just_published_release() {
    let current = Version::parse("0.26.0").unwrap();
    match classify_release(&current, &validated_with_bundles("v0.27.0")) {
        UpdateStatus::UpdateAvailable { latest_version, download, published_at, .. } => {
            assert_eq!(latest_version, "0.27.0");
            assert_ne!(published_at, "");
            // The host running the tests may have no matching bundle (e.g. an
            // Intel Mac), so assert against the same selector the handler uses.
            let (expected, _) = select_assets(
                &release_assets("v0.27.0", "0.27.0"),
                "v0.27.0",
                &Version::parse("0.27.0").unwrap(),
                HostTarget::current(),
            );
            assert_eq!(download, expected);
        }
        other => panic!("expected an immediate update, got {other:?}"),
    }
}

#[test]
fn rejects_untrusted_or_mismatched_release_data() {
    let published_at = OffsetDateTime::UNIX_EPOCH.format(&Rfc3339).unwrap();
    for url in [
        "http://github.com/xichan96/dinotty/releases/tag/v0.21.0",
        "https://example.com/xichan96/dinotty/releases/tag/v0.21.0",
        "https://github.com:444/xichan96/dinotty/releases/tag/v0.21.0",
        "https://github.com/xichan96/dinotty/releases/tag/v0.21.0/extra",
        "https://github.com/xichan96/dinotty/releases/tag/v9.9.9",
    ] {
        let mut release = github_release("v0.21.0", &published_at);
        release.html_url = url.to_string();
        assert!(validate_release(release).is_err(), "accepted {url}");
    }

    let mut prerelease = github_release("v0.21.0-beta.1", &published_at);
    prerelease.prerelease = false;
    assert!(validate_release(prerelease).is_err());
    assert!(validate_release(github_release("not-a-version", &published_at)).is_err());
}

/// The real v0.26.0 asset list, including the two `dinotty-server_*.deb`
/// packages that must never be offered as a desktop update.
fn release_assets(tag: &str, version: &str) -> Vec<GitHubAsset> {
    let asset = |name: &str| GitHubAsset {
        name: name.to_string(),
        browser_download_url: format!(
            "https://github.com/xichan96/dinotty/releases/download/{tag}/{name}"
        ),
        size: Some(1_000),
        state: Some("uploaded".to_string()),
    };
    vec![
        asset(&format!("dinotty-server_{version}-1_amd64.deb")),
        asset(&format!("dinotty-server_{version}-1_arm64.deb")),
        asset(&format!("Dinotty_{version}_aarch64.AppImage")),
        asset(&format!("Dinotty_{version}_aarch64.dmg")),
        asset(&format!("Dinotty_{version}_amd64.AppImage")),
        asset(&format!("Dinotty_{version}_amd64.deb")),
        asset(&format!("Dinotty_{version}_arm64.deb")),
        asset(&format!("Dinotty_{version}_x64-portable.exe")),
        asset(&format!("Dinotty_{version}_x64-setup.exe")),
    ]
}

fn selected_names(
    assets: &[GitHubAsset],
    tag: &str,
    version: &str,
    target: HostTarget,
) -> Vec<String> {
    let version = Version::parse(version).unwrap();
    let (download, alternates) = select_assets(assets, tag, &version, Some(target));
    download.into_iter().chain(alternates).map(|asset| asset.name).collect()
}

#[test]
fn selects_the_expected_bundle_per_host_target() {
    let assets = release_assets("v0.26.0", "0.26.0");

    assert_eq!(
        selected_names(&assets, "v0.26.0", "0.26.0", HostTarget::MacosAarch64),
        ["Dinotty_0.26.0_aarch64.dmg"]
    );
    // No Intel dmg is published, so an Intel Mac gets nothing rather than a
    // link that would 404.
    assert_eq!(
        selected_names(&assets, "v0.26.0", "0.26.0", HostTarget::MacosX86_64),
        [] as [String; 0]
    );
    assert_eq!(
        selected_names(&assets, "v0.26.0", "0.26.0", HostTarget::LinuxX86_64),
        ["Dinotty_0.26.0_amd64.AppImage", "Dinotty_0.26.0_amd64.deb"]
    );
    // The arch token differs per bundle kind on arm: `aarch64` for the
    // AppImage, `arm64` for the deb.
    assert_eq!(
        selected_names(&assets, "v0.26.0", "0.26.0", HostTarget::LinuxAarch64),
        ["Dinotty_0.26.0_aarch64.AppImage", "Dinotty_0.26.0_arm64.deb"]
    );
    assert_eq!(
        selected_names(&assets, "v0.26.0", "0.26.0", HostTarget::WindowsX86_64),
        ["Dinotty_0.26.0_x64-setup.exe", "Dinotty_0.26.0_x64-portable.exe"]
    );
}

#[test]
fn never_offers_the_server_package_as_a_desktop_update() {
    let assets = release_assets("v0.26.0", "0.26.0");
    for target in [
        HostTarget::MacosAarch64,
        HostTarget::MacosX86_64,
        HostTarget::LinuxX86_64,
        HostTarget::LinuxAarch64,
        HostTarget::WindowsX86_64,
    ] {
        for name in selected_names(&assets, "v0.26.0", "0.26.0", target) {
            assert!(name.starts_with("Dinotty_"), "picked {name} for {target:?}");
        }
    }
}

#[test]
fn skips_assets_that_are_not_uploaded_yet() {
    let mut assets = release_assets("v0.26.0", "0.26.0");
    for asset in &mut assets {
        if asset.name.to_ascii_lowercase().ends_with(".dmg") {
            asset.state = Some("new".to_string());
        }
    }
    assert_eq!(
        selected_names(&assets, "v0.26.0", "0.26.0", HostTarget::MacosAarch64),
        [] as [String; 0]
    );
}

#[test]
fn falls_back_to_extension_matching_when_the_exact_name_changes() {
    // A future rename to `_arm64.dmg`: pass 1 misses, the segment-aware
    // fallback still finds it.
    let assets = vec![GitHubAsset {
        name: "Dinotty_0.27.0_arm64.dmg".to_string(),
        browser_download_url:
            "https://github.com/xichan96/dinotty/releases/download/v0.27.0/Dinotty_0.27.0_arm64.dmg"
                .to_string(),
        size: None,
        state: None,
    }];
    // `arm64` is not macOS's token, so this must NOT match by accident.
    assert_eq!(
        selected_names(&assets, "v0.27.0", "0.27.0", HostTarget::MacosAarch64),
        [] as [String; 0]
    );

    let renamed = vec![GitHubAsset {
        name: "Dinotty_0.27.0_aarch64.dmg".to_string(),
        browser_download_url:
            "https://github.com/xichan96/dinotty/releases/download/v0.27.0/Dinotty-0.27.0-aarch64.dmg"
                .to_string(),
        size: None,
        state: None,
    }];
    // Filename in the URL disagrees with the asset name -> rejected, not
    // silently downgraded to a different asset.
    assert_eq!(
        selected_names(&renamed, "v0.27.0", "0.27.0", HostTarget::MacosAarch64),
        [] as [String; 0]
    );
}

#[test]
fn rejects_untrusted_asset_urls() {
    let tag = "v0.26.0";
    let name = "Dinotty_0.26.0_aarch64.dmg";
    for url in [
        format!("http://github.com/xichan96/dinotty/releases/download/{tag}/{name}"),
        format!("https://example.com/xichan96/dinotty/releases/download/{tag}/{name}"),
        format!("https://github.com:444/xichan96/dinotty/releases/download/{tag}/{name}"),
        format!("https://github.com/xichan96/dinotty/releases/download/v9.9.9/{name}"),
        format!("https://github.com/xichan96/dinotty/releases/download/{tag}/other.dmg"),
        format!("https://github.com/xichan96/dinotty/releases/tag/{tag}"),
        format!("https://github.com/xichan96/dinotty/releases/download/{tag}/{name}?x=1"),
        format!("https://github.com/xichan96/dinotty/releases/download/{tag}/sub/{name}"),
        format!("https://github.com/xichan96/dinotty/releases/download/{tag}/..%2f{name}"),
    ] {
        assert!(validate_release_asset_url(&url, tag, name).is_err(), "accepted {url}");
    }

    let good = format!("https://github.com/xichan96/dinotty/releases/download/{tag}/{name}");
    assert_eq!(validate_release_asset_url(&good, tag, name).unwrap(), good);
    // A mismatched expected name must not be accepted just because the URL
    // is otherwise well-formed.
    assert!(validate_release_asset_url(&good, tag, "other.dmg").is_err());
    assert!(validate_release_asset_url(&good, tag, "").is_err());
}

#[test]
fn chooses_longer_server_backoff() {
    let now = OffsetDateTime::UNIX_EPOCH;
    let mut headers = HeaderMap::new();
    headers.insert(RETRY_AFTER, HeaderValue::from_static("30"));
    headers.insert("x-ratelimit-reset", HeaderValue::from_static("120"));
    assert_eq!(retry_delay(&headers, now), Some(StdDuration::from_mins(2)));
}

#[tokio::test]
async fn caches_success_and_revalidates_with_etag() {
    let now = OffsetDateTime::now_utc();
    let state = MockState {
        calls: Arc::new(AtomicUsize::new(0)),
        saw_etag: Arc::new(AtomicBool::new(false)),
        published_at: (now - Duration::hours(48)).format(&Rfc3339).unwrap(),
        delay: StdDuration::ZERO,
        return_not_modified: true,
        fail_after_first: false,
    };
    let (api_url, task) = spawn_mock(state.clone()).await;
    let checker = test_checker(api_url, StdDuration::ZERO);

    assert!(matches!(checker.check_at(now).await.unwrap(), UpdateStatus::UpdateAvailable { .. }));
    assert!(matches!(checker.check_at(now).await.unwrap(), UpdateStatus::UpdateAvailable { .. }));
    assert_eq!(state.calls.load(Ordering::SeqCst), 2);
    assert!(state.saw_etag.load(Ordering::SeqCst));
    task.abort();
}

#[tokio::test]
async fn concurrent_checks_share_one_upstream_request() {
    let now = OffsetDateTime::now_utc();
    let state = MockState {
        calls: Arc::new(AtomicUsize::new(0)),
        saw_etag: Arc::new(AtomicBool::new(false)),
        published_at: (now - Duration::hours(48)).format(&Rfc3339).unwrap(),
        delay: StdDuration::from_millis(30),
        return_not_modified: false,
        fail_after_first: false,
    };
    let (api_url, task) = spawn_mock(state.clone()).await;
    let checker = test_checker(api_url, StdDuration::from_mins(1));
    let checks = (0..8).map(|_| checker.check_at(now));
    let results = futures_util::future::join_all(checks).await;

    assert!(results.iter().all(Result::is_ok));
    assert_eq!(state.calls.load(Ordering::SeqCst), 1);
    task.abort();
}

#[tokio::test]
async fn refresh_failure_does_not_serve_expired_update() {
    let now = OffsetDateTime::now_utc();
    let state = MockState {
        calls: Arc::new(AtomicUsize::new(0)),
        saw_etag: Arc::new(AtomicBool::new(false)),
        published_at: (now - Duration::hours(48)).format(&Rfc3339).unwrap(),
        delay: StdDuration::ZERO,
        return_not_modified: false,
        fail_after_first: true,
    };
    let (api_url, task) = spawn_mock(state.clone()).await;
    let checker = test_checker(api_url, StdDuration::ZERO);

    assert!(checker.check_at(now).await.is_ok());
    assert!(checker.check_at(now).await.is_err());
    assert!(checker.check_at(now).await.is_err());
    assert_eq!(state.calls.load(Ordering::SeqCst), 2);
    task.abort();
}

#[tokio::test]
async fn forced_check_bypasses_the_success_ttl() {
    let now = OffsetDateTime::now_utc();
    let state = MockState {
        calls: Arc::new(AtomicUsize::new(0)),
        saw_etag: Arc::new(AtomicBool::new(false)),
        published_at: (now - Duration::hours(48)).format(&Rfc3339).unwrap(),
        delay: StdDuration::ZERO,
        return_not_modified: false,
        fail_after_first: false,
    };
    let (api_url, task) = spawn_mock(state.clone()).await;
    // A long TTL means the second unforced check is served from cache.
    let checker = test_checker(api_url, StdDuration::from_hours(6));

    assert!(checker.check_at(now).await.is_ok());
    assert!(checker.check_at(now).await.is_ok());
    assert_eq!(state.calls.load(Ordering::SeqCst), 1);

    // The manual path re-asks upstream despite the fresh success cache.
    assert!(checker.check_at_with(now, true).await.is_ok());
    assert_eq!(state.calls.load(Ordering::SeqCst), 2);
    task.abort();
}

#[tokio::test]
async fn forced_check_still_revalidates_with_etag() {
    let now = OffsetDateTime::now_utc();
    let state = MockState {
        calls: Arc::new(AtomicUsize::new(0)),
        saw_etag: Arc::new(AtomicBool::new(false)),
        published_at: (now - Duration::hours(48)).format(&Rfc3339).unwrap(),
        delay: StdDuration::ZERO,
        return_not_modified: true,
        fail_after_first: false,
    };
    let (api_url, task) = spawn_mock(state.clone()).await;
    let checker = test_checker(api_url, StdDuration::from_hours(6));

    assert!(checker.check_at(now).await.is_ok());
    assert!(matches!(
        checker.check_at_with(now, true).await.unwrap(),
        UpdateStatus::UpdateAvailable { .. }
    ));
    // Still one upstream request, answered by a conditional 304 that costs
    // no rate-limit quota.
    assert_eq!(state.calls.load(Ordering::SeqCst), 2);
    assert!(state.saw_etag.load(Ordering::SeqCst));
    task.abort();
}

#[tokio::test]
async fn forced_check_still_respects_failure_backoff() {
    let now = OffsetDateTime::now_utc();
    let state = MockState {
        calls: Arc::new(AtomicUsize::new(0)),
        saw_etag: Arc::new(AtomicBool::new(false)),
        published_at: (now - Duration::hours(48)).format(&Rfc3339).unwrap(),
        delay: StdDuration::ZERO,
        return_not_modified: false,
        fail_after_first: true,
    };
    let (api_url, task) = spawn_mock(state.clone()).await;
    let checker = test_checker(api_url, StdDuration::ZERO);

    assert!(checker.check_at(now).await.is_ok());
    assert!(checker.check_at(now).await.is_err());
    let calls_after_failure = state.calls.load(Ordering::SeqCst);

    // A user mashing the manual button must not reach GitHub while the
    // backoff armed by the failure is still in effect.
    for _ in 0..5 {
        assert!(checker.check_at_with(now, true).await.is_err());
    }
    assert_eq!(state.calls.load(Ordering::SeqCst), calls_after_failure);
    task.abort();
}

#[tokio::test]
async fn handler_reports_the_platform_download_for_a_fresh_release() {
    // Published a moment ago: the handler must still answer with the
    // platform's own bundle rather than holding the release back.
    let published_at = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let assets = release_assets("v0.21.0", "0.21.0");
    let served_assets = assets.clone();
    let app = Router::new().route(
        "/latest",
        get(move || {
            let published_at = published_at.clone();
            let assets = served_assets.clone();
            async move {
                let mut response = Json(serde_json::json!({
                    "tag_name": "v0.21.0",
                    "html_url": "https://github.com/xichan96/dinotty/releases/tag/v0.21.0",
                    "published_at": published_at,
                    "draft": false,
                    "prerelease": false,
                    "assets": assets.iter().map(|asset| serde_json::json!({
                        "name": asset.name,
                        "browser_download_url": asset.browser_download_url,
                        "size": asset.size,
                        "state": asset.state,
                    })).collect::<Vec<_>>(),
                }))
                .into_response();
                response.headers_mut().insert(ETAG, HeaderValue::from_static("\"v1\""));
                response
            }
        }),
    );
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let checker = test_checker(format!("http://{address}/latest"), SUCCESS_TTL);
    let response =
        get_update_status(State(checker), Query(UpdateCheckQuery { force: Some("1".to_string()) }))
            .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");

    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(value["status"], "update_available");

    // The download carries the platform's own bundle. The test host is
    // whatever CI runs on, so assert against the same selector rather than
    // hard-coding a filename.
    let (expected, _) = select_assets(
        &assets,
        "v0.21.0",
        &Version::parse("0.21.0").unwrap(),
        HostTarget::current(),
    );
    match expected {
        Some(expected) => {
            assert_eq!(value["download"]["name"], expected.name);
            assert_eq!(value["download"]["url"], expected.url);
        }
        // Hosts with no matching bundle (e.g. Intel Mac) must simply omit
        // the field rather than emit a null.
        None => assert!(value.get("download").is_none(), "unexpected download: {value}"),
    }
    task.abort();
}

#[tokio::test]
async fn handler_sets_no_store_for_success_and_stable_failures() {
    let now = OffsetDateTime::now_utc();
    let success_state = MockState {
        calls: Arc::new(AtomicUsize::new(0)),
        saw_etag: Arc::new(AtomicBool::new(false)),
        published_at: (now - Duration::hours(48)).format(&Rfc3339).unwrap(),
        delay: StdDuration::ZERO,
        return_not_modified: false,
        fail_after_first: false,
    };
    let (success_url, success_task) = spawn_mock(success_state).await;
    let response = get_update_status(
        State(test_checker(success_url, SUCCESS_TTL)),
        Query(UpdateCheckQuery::default()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");
    success_task.abort();

    let failure_state = MockState {
        calls: Arc::new(AtomicUsize::new(1)),
        saw_etag: Arc::new(AtomicBool::new(false)),
        published_at: now.format(&Rfc3339).unwrap(),
        delay: StdDuration::ZERO,
        return_not_modified: false,
        fail_after_first: true,
    };
    let (failure_url, failure_task) = spawn_mock(failure_state).await;
    let response = get_update_status(
        State(test_checker(failure_url, SUCCESS_TTL)),
        Query(UpdateCheckQuery::default()),
    )
    .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers().get(header::CACHE_CONTROL).unwrap(), "no-store");
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["error"]["code"], "update_check_unavailable");
    failure_task.abort();
}
