use std::{sync::Arc, time::Duration as StdDuration};

use axum::{
    extract::{FromRef, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use reqwest::header::{ACCEPT, ETAG, IF_NONE_MATCH, RETRY_AFTER, USER_AGENT};
use semver::Version;
use serde::{Deserialize, Serialize};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};
use tokio::{sync::Mutex, time::Instant};

use crate::error::AppError;
use crate::plugin::HostTarget;

const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/xichan96/dinotty/releases/latest";
const RELEASE_PATH_PREFIX: &str = "/xichan96/dinotty/releases/tag/";
const DOWNLOAD_PATH_PREFIX: &str = "/xichan96/dinotty/releases/download/";
/// Every desktop bundle is named from `tauri.conf.json`'s `productName`. The
/// standalone server's releases are lowercase (`dinotty-server_0.26.0-1_amd64.deb`),
/// so requiring this exact prefix is what keeps `select_assets` from offering the
/// server package as a desktop update.
const ASSET_NAME_PREFIX: &str = "Dinotty_";
const GITHUB_ACCEPT: &str = "application/vnd.github+json";
const GITHUB_API_VERSION: &str = "2022-11-28";
const SUCCESS_TTL: StdDuration = StdDuration::from_hours(6);
const FAILURE_BACKOFF: StdDuration = StdDuration::from_mins(10);
const MAX_FAILURE_BACKOFF: StdDuration = StdDuration::from_hours(6);

pub type UpdateCheckState = Arc<UpdateChecker>;

#[derive(Debug, Clone, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
    published_at: String,
    draft: bool,
    prerelease: bool,
    /// Absent from a release with no uploaded artifacts, and from older
    /// mocked payloads, so this must default rather than fail the whole check.
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: Option<u64>,
    /// GitHub reports `"uploaded"` once the artifact is downloadable; anything
    /// else (e.g. `"new"`) means the release is mid-publish and the URL would 404.
    #[serde(default)]
    state: Option<String>,
}

/// Which desktop bundle an asset is, which decides both the file extension and
/// the architecture spelling inside the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Dmg,
    #[serde(rename = "appimage")]
    AppImage,
    Deb,
    Nsis,
    Portable,
}

impl AssetKind {
    const fn extension(self) -> &'static str {
        match self {
            Self::Dmg => ".dmg",
            Self::AppImage => ".appimage",
            Self::Deb => ".deb",
            Self::Nsis | Self::Portable => ".exe",
        }
    }

    /// The arch token this bundle kind uses. The four spellings are not
    /// interchangeable: `AppImage` says `aarch64` where deb says `arm64`, and
    /// Windows says `x64` where Linux says `amd64`.
    const fn arch_token(self, target: HostTarget) -> Option<&'static str> {
        match (self, target) {
            (Self::Dmg, HostTarget::MacosAarch64) | (Self::AppImage, HostTarget::LinuxAarch64) => {
                Some("aarch64")
            }
            (Self::Dmg, HostTarget::MacosX86_64)
            | (Self::Nsis | Self::Portable, HostTarget::WindowsX86_64) => Some("x64"),
            (Self::AppImage | Self::Deb, HostTarget::LinuxX86_64) => Some("amd64"),
            (Self::Deb, HostTarget::LinuxAarch64) => Some("arm64"),
            _ => None,
        }
    }

    /// The suffix Windows bundles carry between the arch token and `.exe`.
    const fn windows_suffix(self) -> Option<&'static str> {
        match self {
            Self::Nsis => Some("-setup"),
            Self::Portable => Some("-portable"),
            _ => None,
        }
    }
}

/// A downloadable installer, already vetted as an official release asset URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DownloadAsset {
    pub name: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    pub kind: AssetKind,
}

#[derive(Debug, Clone)]
struct ValidatedRelease {
    version: Version,
    release_url: String,
    /// The publication timestamp, echoed to clients exactly as GitHub sent it.
    published_at: String,
    download: Option<DownloadAsset>,
    alternates: Vec<DownloadAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum UpdateStatus {
    UpToDate {
        current_version: String,
        latest_version: String,
    },
    UpdateAvailable {
        current_version: String,
        latest_version: String,
        published_at: String,
        release_url: String,
        /// The installer for the platform the server is running on. Absent when
        /// the release ships nothing this platform can use (e.g. an Intel Mac,
        /// for which no `.dmg` is published), which is a graceful state the UI
        /// falls back from to the release page.
        #[serde(skip_serializing_if = "Option::is_none")]
        download: Option<DownloadAsset>,
        /// Lower-preference bundles for the same platform (Linux `.deb`
        /// alongside the preferred `.AppImage`).
        #[serde(skip_serializing_if = "Vec::is_empty")]
        alternates: Vec<DownloadAsset>,
    },
}

#[derive(Default)]
struct Cache {
    release: Option<ValidatedRelease>,
    etag: Option<String>,
    validated_at: Option<Instant>,
    backoff_until: Option<Instant>,
}

struct CheckerConfig {
    api_url: String,
    success_ttl: StdDuration,
    failure_backoff: StdDuration,
    max_failure_backoff: StdDuration,
}

pub struct UpdateChecker {
    client: reqwest::Client,
    current_version: Version,
    user_agent: String,
    config: CheckerConfig,
    cache: Mutex<Cache>,
}

impl UpdateChecker {
    /// Creates a checker for the official Dinotty release feed.
    ///
    /// # Panics
    ///
    /// Panics if the package version embedded by Cargo is not valid semantic versioning.
    #[must_use]
    pub fn new() -> UpdateCheckState {
        let client = reqwest::Client::builder()
            .connect_timeout(StdDuration::from_secs(3))
            .timeout(StdDuration::from_secs(8))
            .build()
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "failed to configure update-check HTTP client; using defaults");
                reqwest::Client::new()
            });
        let current_version = Version::parse(env!("CARGO_PKG_VERSION"))
            .unwrap_or_else(|error| panic!("CARGO_PKG_VERSION must be valid semver: {error}"));

        Arc::new(Self {
            client,
            user_agent: format!("dinotty/{current_version}"),
            current_version,
            config: CheckerConfig {
                api_url: GITHUB_LATEST_RELEASE_URL.to_string(),
                success_ttl: SUCCESS_TTL,
                failure_backoff: FAILURE_BACKOFF,
                max_failure_backoff: MAX_FAILURE_BACKOFF,
            },
            cache: Mutex::new(Cache::default()),
        })
    }

    async fn check(&self) -> Result<UpdateStatus, String> {
        self.check_at(OffsetDateTime::now_utc()).await
    }

    /// A user-initiated check. `force` skips only the success-TTL reuse below;
    /// the failure backoff still applies, so a manual button cannot be used to
    /// hammer the GitHub API. The request keeps sending `If-None-Match`, so an
    /// unchanged release still answers with a cheap 304 that costs no quota.
    async fn check_forced(&self) -> Result<UpdateStatus, String> {
        self.check_at_with(OffsetDateTime::now_utc(), true).await
    }

    async fn check_at(&self, now: OffsetDateTime) -> Result<UpdateStatus, String> {
        self.check_at_with(now, false).await
    }

    async fn check_at_with(
        &self,
        now: OffsetDateTime,
        force: bool,
    ) -> Result<UpdateStatus, String> {
        let monotonic_now = Instant::now();
        let mut cache = self.cache.lock().await;

        if !force && self.cache_is_usable(&cache, monotonic_now) {
            return cache
                .release
                .as_ref()
                .map(|release| classify_release(&self.current_version, release))
                .ok_or_else(|| "usable cache did not contain a release".to_string());
        }

        if cache.backoff_until.is_some_and(|until| monotonic_now < until) {
            return Err("update check is in failure backoff".to_string());
        }

        match self.refresh(&mut cache, monotonic_now, now).await {
            Ok(status) => Ok(status),
            Err(failure) => {
                let delay =
                    failure.retry_after.map_or(self.config.failure_backoff, |server_delay| {
                        server_delay.max(self.config.failure_backoff)
                    });
                cache.backoff_until =
                    Some(monotonic_now + delay.min(self.config.max_failure_backoff));
                tracing::warn!(reason = %failure.message, "GitHub update check unavailable");
                Err(failure.message)
            }
        }
    }

    fn cache_is_usable(&self, cache: &Cache, monotonic_now: Instant) -> bool {
        let Some(validated_at) = cache.validated_at else {
            return false;
        };
        monotonic_now.saturating_duration_since(validated_at) < self.config.success_ttl
    }

    async fn refresh(
        &self,
        cache: &mut Cache,
        monotonic_now: Instant,
        now: OffsetDateTime,
    ) -> Result<UpdateStatus, RefreshFailure> {
        let mut request = self
            .client
            .get(&self.config.api_url)
            .header(ACCEPT, GITHUB_ACCEPT)
            .header("X-GitHub-Api-Version", GITHUB_API_VERSION)
            .header(USER_AGENT, &self.user_agent);
        if let Some(etag) = &cache.etag {
            request = request.header(IF_NONE_MATCH, etag);
        }

        let response = request.send().await.map_err(|error| RefreshFailure {
            message: format!("request failed: {error}"),
            retry_after: None,
        })?;
        let status = response.status();

        if status == reqwest::StatusCode::NOT_MODIFIED {
            let release = cache.release.as_ref().ok_or_else(|| RefreshFailure {
                message: "GitHub returned 304 without a cached release".to_string(),
                retry_after: None,
            })?;
            cache.validated_at = Some(monotonic_now);
            cache.backoff_until = None;
            return Ok(classify_release(&self.current_version, release));
        }

        if !status.is_success() {
            let retry_after = retry_delay(response.headers(), now);
            return Err(RefreshFailure {
                message: format!("GitHub returned HTTP {status}"),
                retry_after,
            });
        }

        let etag =
            response.headers().get(ETAG).and_then(|value| value.to_str().ok()).map(str::to_owned);
        let release: GitHubRelease = response.json().await.map_err(|error| RefreshFailure {
            message: format!("invalid GitHub response: {error}"),
            retry_after: None,
        })?;
        let release = validate_release(release)
            .map_err(|message| RefreshFailure { message, retry_after: None })?;

        cache.validated_at = Some(monotonic_now);
        cache.release = Some(release);
        cache.etag = etag;
        cache.backoff_until = None;

        cache
            .release
            .as_ref()
            .map(|release| classify_release(&self.current_version, release))
            .ok_or_else(|| RefreshFailure {
                message: "validated release was not cached".to_string(),
                retry_after: None,
            })
    }
}

struct RefreshFailure {
    message: String,
    retry_after: Option<StdDuration>,
}

fn validate_release(release: GitHubRelease) -> Result<ValidatedRelease, String> {
    if release.draft || release.prerelease {
        return Err("latest release was marked draft or prerelease".to_string());
    }

    let version_text = release.tag_name.strip_prefix('v').unwrap_or(&release.tag_name);
    let version = Version::parse(version_text)
        .map_err(|error| format!("invalid release tag {}: {error}", release.tag_name))?;
    if !version.pre.is_empty() {
        return Err("latest release tag contains a prerelease version".to_string());
    }

    // The timestamp is echoed to clients verbatim, so reject a release whose
    // publication time is not a real RFC3339 instant rather than forwarding it.
    OffsetDateTime::parse(&release.published_at, &Rfc3339)
        .map_err(|error| format!("invalid published_at: {error}"))?;
    let release_url = validate_release_url(&release.html_url, &release.tag_name)?;
    let (download, alternates) =
        select_assets(&release.assets, &release.tag_name, &version, HostTarget::current());

    Ok(ValidatedRelease {
        version,
        release_url,
        published_at: release.published_at,
        download,
        alternates,
    })
}

/// Picks the installer(s) matching this platform, preferring the earlier entries
/// of [`asset_preferences`].
///
/// An asset that fails [`validate_release_asset_url`] is dropped rather than
/// failing the whole check: a release with one malformed asset should still be
/// announced, just without a download link.
fn select_assets(
    assets: &[GitHubAsset],
    tag: &str,
    version: &Version,
    target: Option<HostTarget>,
) -> (Option<DownloadAsset>, Vec<DownloadAsset>) {
    let Some(target) = target else {
        return (None, Vec::new());
    };
    let eligible: Vec<&GitHubAsset> = assets
        .iter()
        .filter(|asset| asset.state.as_deref().is_none_or(|state| state == "uploaded"))
        .collect();

    // One asset per preferred kind, best kind first, so `download` is the head
    // and the remaining kinds become `alternates`.
    let mut found: Vec<DownloadAsset> = asset_preferences(target)
        .iter()
        .filter_map(|kind| {
            // Try the expected name first so an unrelated similarly-named
            // bundle cannot displace the canonical one.
            let exact = format!(
                "{ASSET_NAME_PREFIX}{version}_{}{}{}",
                kind.arch_token(target).unwrap_or_default(),
                kind.windows_suffix().unwrap_or_default(),
                kind.extension()
            );
            let candidate =
                eligible
                    .iter()
                    .find(|asset| asset.name.eq_ignore_ascii_case(&exact))
                    .or_else(|| eligible.iter().find(|asset| asset.name_matches(*kind, target)))?;
            let url =
                validate_release_asset_url(&candidate.browser_download_url, tag, &candidate.name)
                    .ok()?;
            Some(DownloadAsset {
                name: candidate.name.clone(),
                url,
                size: candidate.size,
                kind: *kind,
            })
        })
        .collect();

    let download = if found.is_empty() { None } else { Some(found.remove(0)) };
    (download, found)
}

/// The bundles to offer this platform, best first.
fn asset_preferences(target: HostTarget) -> &'static [AssetKind] {
    match target {
        HostTarget::MacosAarch64 | HostTarget::MacosX86_64 => &[AssetKind::Dmg],
        HostTarget::WindowsX86_64 => &[AssetKind::Nsis, AssetKind::Portable],
        HostTarget::LinuxX86_64 | HostTarget::LinuxAarch64 => {
            &[AssetKind::AppImage, AssetKind::Deb]
        }
    }
}

impl GitHubAsset {
    /// Fallback matcher for a bundle whose version or arch spelling drifted from
    /// the expected name. Deliberately stricter than a substring test: the arch
    /// token must be its own `-`/`_`-delimited segment, so `amd64` cannot match
    /// inside `Dinotty_0.27.0_x86_64_amd64_extra.AppImage`-style names by luck.
    fn name_matches(&self, kind: AssetKind, target: HostTarget) -> bool {
        let Some(token) = kind.arch_token(target) else {
            return false;
        };
        let name = self.name.to_ascii_lowercase();
        if !name.starts_with(&ASSET_NAME_PREFIX.to_ascii_lowercase())
            || !name.ends_with(kind.extension())
        {
            return false;
        }
        let has_segment = name.split(['-', '_', '.']).any(|segment| segment == token);
        match kind.windows_suffix() {
            Some(suffix) => {
                // `-setup` must not be matched by the portable rule, or vice versa.
                let stem = &name[..name.len() - kind.extension().len()];
                stem.ends_with(suffix)
            }
            None => has_segment && !name.contains("-portable"),
        }
    }
}

/// Accepts only an official Dinotty release-asset URL, and only when its
/// filename and tag agree with the asset the caller believes it is fetching.
///
/// Public so the desktop download command can re-validate independently: the
/// URL crosses the webview IPC boundary, which is untrusted input.
///
/// # Errors
///
/// Returns an error when `raw_url` is not a well-formed URL, or when it is not
/// an `https://github.com/xichan96/dinotty/releases/download/{tag}/{name}` URL
/// matching `expected_tag` and `expected_name`.
pub fn validate_release_asset_url(
    raw_url: &str,
    expected_tag: &str,
    expected_name: &str,
) -> Result<String, String> {
    let url =
        reqwest::Url::parse(raw_url).map_err(|error| format!("invalid asset URL: {error}"))?;
    let path_is_exact = url
        .path()
        .strip_prefix(DOWNLOAD_PATH_PREFIX)
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(tag, file)| tag == expected_tag && file == expected_name);
    let valid = url.scheme() == "https"
        && url.host_str() == Some("github.com")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && !expected_tag.is_empty()
        && !expected_name.is_empty()
        && !expected_name.contains('/')
        && !expected_name.contains("..")
        && path_is_exact;
    if !valid {
        return Err("asset URL is not an official Dinotty release asset URL".to_string());
    }
    Ok(url.into())
}

fn validate_release_url(raw_url: &str, expected_tag: &str) -> Result<String, String> {
    let url =
        reqwest::Url::parse(raw_url).map_err(|error| format!("invalid release URL: {error}"))?;
    let tag = url.path().strip_prefix(RELEASE_PATH_PREFIX);
    let valid = url.scheme() == "https"
        && url.host_str() == Some("github.com")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && tag == Some(expected_tag)
        && !expected_tag.is_empty();
    if !valid {
        return Err("release URL is not an official Dinotty release URL".to_string());
    }
    Ok(url.into())
}

/// A newer release is announced the moment GitHub publishes it: there is no
/// notification delay. A release whose bundles are still uploading is held back
/// by [`select_assets`] alone, which ignores assets that are not `uploaded` yet.
fn classify_release(current_version: &Version, release: &ValidatedRelease) -> UpdateStatus {
    let latest_version = release.version.to_string();
    let current_version_text = current_version.to_string();

    if release.version <= *current_version {
        return UpdateStatus::UpToDate { current_version: current_version_text, latest_version };
    }
    UpdateStatus::UpdateAvailable {
        current_version: current_version_text,
        latest_version,
        published_at: release.published_at.clone(),
        release_url: release.release_url.clone(),
        download: release.download.clone(),
        alternates: release.alternates.clone(),
    }
}

fn retry_delay(headers: &HeaderMap, now: OffsetDateTime) -> Option<StdDuration> {
    let retry_after = headers
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .map(StdDuration::from_secs);
    let rate_limit_reset = headers
        .get("x-ratelimit-reset")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<i64>().ok())
        .and_then(|reset| reset.checked_sub(now.unix_timestamp()))
        .and_then(|seconds| u64::try_from(seconds).ok())
        .map(StdDuration::from_secs);

    retry_after.into_iter().chain(rate_limit_reset).max()
}

/// Query for the update-check endpoint. `force` is matched by presence rather
/// than parsed as a `bool` so a hand-typed `?force=abc` reads as "no force"
/// instead of rejecting the request with a 400.
#[derive(Debug, Default, Deserialize)]
pub struct UpdateCheckQuery {
    #[serde(default)]
    force: Option<String>,
}

impl UpdateCheckQuery {
    fn is_forced(&self) -> bool {
        matches!(self.force.as_deref(), Some("1" | "true" | "yes"))
    }
}

pub async fn get_update_status(
    State(checker): State<UpdateCheckState>,
    Query(query): Query<UpdateCheckQuery>,
) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let status =
        if query.is_forced() { checker.check_forced().await } else { checker.check().await };
    match status {
        Ok(status) => (StatusCode::OK, headers, Json(status)).into_response(),
        Err(_) => AppError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "update_check_unavailable",
            "update check is unavailable",
        )
        .no_store()
        .into_response(),
    }
}

/// Update-check route, shared by every host.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    UpdateCheckState: FromRef<S>,
{
    Router::new().route("/api/update-check", get(get_update_status))
}

#[cfg(test)]
#[path = "update_check_tests.rs"]
mod tests;
