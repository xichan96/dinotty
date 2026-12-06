use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderMap, Response, StatusCode},
    response::IntoResponse,
    Json,
};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::session::SessionManager;

use super::io::load_settings;
use super::{config_dir, SettingsState};

#[must_use]
pub fn log_dir() -> PathBuf {
    config_dir().join("logs")
}

#[must_use]
pub fn log_file_path() -> PathBuf {
    log_dir().join("dinotty.log")
}

/// Initialize the global tracing subscriber based on `settings.log`.
///
/// When `log.enabled` is true, mounts both a stderr layer and a non-blocking
/// file appender writing to `log.path` (or `log_file_path()` if unset), and
/// returns a `WorkerGuard` the caller must keep alive for the process
/// lifetime to ensure buffered writes are flushed. When disabled, mounts a
/// stderr-only subscriber and returns `None`.
///
/// Shared by the `dinotty serve` CLI (`src/main.rs`) and the Tauri desktop /
/// embedded server (`src-tauri/src/main.rs`) so every entry point honors
/// `settings.log.*` uniformly.
///
/// # Panics
///
/// Panics on failure to create the log directory or open the log file,
/// matching prior inline behavior - a misconfigured `log.path` should
/// surface loudly rather than silently swallow logs.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "a misconfigured log path must fail loudly at startup; see # Panics"
)]
pub fn init_logging() -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let settings = load_settings();

    let env_filter = || {
        tracing_subscriber::EnvFilter::new(
            std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()),
        )
    };

    if !settings.log.enabled {
        tracing_subscriber::registry()
            .with(env_filter())
            .with(tracing_subscriber::fmt::layer())
            .init();
        return None;
    }

    let log_path = if settings.log.path.is_empty() {
        let dir = log_dir();
        std::fs::create_dir_all(&dir).expect("failed to create log directory");
        log_file_path()
    } else {
        let path = PathBuf::from(&settings.log.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("failed to create log directory");
        }
        path
    };

    let max_bytes = settings.log.max_size_mb * 1024 * 1024;
    if log_path.exists() {
        if let Ok(metadata) = std::fs::metadata(&log_path) {
            if metadata.len() > max_bytes {
                let backup_path = log_path.with_extension("log.1");
                let _ = std::fs::rename(&log_path, &backup_path);
            }
        }
    }

    let file = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&log_path)
        .expect("failed to create log file");

    let (non_blocking, guard) = tracing_appender::non_blocking(file);

    tracing_subscriber::registry()
        .with(env_filter())
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .with(tracing_subscriber::fmt::layer().with_writer(non_blocking))
        .init();

    tracing::info!("File logging enabled: {:?}", log_path);
    Some(guard)
}

/// Stderr-only tracing subscriber for the MCP stdio proxy. Stdout is the
/// JSON-RPC channel there, so `fmt::layer()`'s default stdout writer must
/// never be used (the file-disabled branch of [`init_logging`] would corrupt
/// the protocol).
#[must_use]
pub fn init_stderr_logging() -> Option<tracing_appender::non_blocking::WorkerGuard> {
    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new(
            std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()),
        ))
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .init();
    None
}

#[allow(clippy::unused_async, clippy::missing_panics_doc)]
#[expect(
    clippy::expect_used,
    reason = "status, headers and body are all statically known to be valid"
)]
pub async fn get_log(
    State(state): State<(Arc<SessionManager>, SettingsState)>,
) -> impl IntoResponse {
    let settings = state.1.read().await;
    if !settings.log.enabled {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .body(Body::from("日志保存未启用"))
            .expect("static status and headers are always valid");
    }

    let path = if settings.log.path.is_empty() {
        log_file_path()
    } else {
        PathBuf::from(&settings.log.path)
    };

    if !path.exists() {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .body(Body::from("暂无日志"))
            .expect("static status and headers are always valid");
    }

    // Read last 1MB of log to avoid overwhelming the browser
    let read_size: usize = 1024 * 1024; // 1MB

    match std::fs::read(&path) {
        Ok(data) => {
            let content = if data.len() > read_size {
                let start = data.len() - read_size;
                String::from_utf8_lossy(&data[start..]).into_owned()
            } else {
                String::from_utf8_lossy(&data).into_owned()
            };
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
                .body(Body::from(content))
                .expect("static status and headers are always valid")
        }
        Err(_) => Response::builder()
            .status(StatusCode::INTERNAL_SERVER_ERROR)
            .body(Body::from("读取日志失败"))
            .expect("static status and body are always valid"),
    }
}

/// An error the frontend of a browser could not handle, as the page reports it.
#[derive(serde::Deserialize)]
pub struct ClientError {
    /// What raised it: `vue`, `window` or `promise`.
    source: String,
    message: String,
    #[serde(default)]
    stack: String,
    /// Where it happened: the component, or the file and its line.
    #[serde(default, rename = "where")]
    origin: String,
    #[serde(default)]
    pane: String,
}

/// What a page sends at once. It batches its reports.
#[derive(serde::Deserialize)]
pub struct ClientLog {
    errors: Vec<ClientError>,
}

/// The reports one request may add to the log. The rest of the request is dropped.
const MAX_ERRORS_PER_REQUEST: usize = 10;
/// The reports all pages together may add to the log in one minute. A frontend
/// in a broken loop must not push everything else out of the log.
const MAX_REPORTS_PER_MINUTE: u32 = 120;
const MAX_SOURCE_CHARS: usize = 16;
const MAX_FIELD_CHARS: usize = 200;
const MAX_MESSAGE_CHARS: usize = 512;
const MAX_STACK_CHARS: usize = 2048;
const MAX_BROWSER_CHARS: usize = 160;

/// `POST /api/log/client`
///
/// The errors a page could not handle, for the log of the server, next to
/// what the server itself did at the same moment. Until now they went to the
/// console of the browser and nowhere else, which is nowhere on a phone.
#[allow(clippy::unused_async)]
pub async fn post_client_log(headers: HeaderMap, Json(report): Json<ClientLog>) -> StatusCode {
    let requested = report.errors.len();
    let admitted = admit(requested, now_secs());
    for error in report.errors.iter().take(admitted.min(MAX_ERRORS_PER_REQUEST)) {
        tracing::warn!(
            target: "dinotty_frontend",
            "frontend error: {} (source={} pane={} at={} browser={})",
            one_line(&error.message, MAX_MESSAGE_CHARS),
            one_line(&error.source, MAX_SOURCE_CHARS),
            one_line(&error.pane, MAX_FIELD_CHARS),
            one_line(&error.origin, MAX_FIELD_CHARS),
            browser(&headers),
        );
        let stack = keep_lines(&error.stack, MAX_STACK_CHARS);
        if !stack.trim().is_empty() {
            tracing::warn!(target: "dinotty_frontend", "frontend error stack:\n{stack}");
        }
    }
    if admitted < requested {
        tracing::warn!(
            target: "dinotty_frontend",
            "frontend error reports dropped: {} over the limit for this minute",
            requested - admitted
        );
    }
    StatusCode::NO_CONTENT
}

/// The reports written in the current minute, and which minute that is.
static REPORTS_THIS_MINUTE: Mutex<(u64, u32)> = Mutex::new((0, 0));

/// How many of `requested` reports may be written, given what was written in
/// the minute that contains `now_secs`.
fn admit(requested: usize, now_secs: u64) -> usize {
    let mut written = REPORTS_THIS_MINUTE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let minute = now_secs / 60;
    if written.0 != minute {
        *written = (minute, 0);
    }
    // No body holds more than `u32::MAX` reports; a count beyond that is over the limit anyway.
    let admitted = u32::try_from(requested)
        .unwrap_or(u32::MAX)
        .min(MAX_REPORTS_PER_MINUTE.saturating_sub(written.1));
    written.1 += admitted;
    admitted as usize
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs())
}

/// The browser a report came from, on one line.
fn browser(headers: &HeaderMap) -> String {
    headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map_or_else(|| "-".to_string(), |agent| one_line(agent, MAX_BROWSER_CHARS))
}

/// `text` on one line, with at most `max` characters: a report must not be
/// able to forge a line of the log.
fn one_line(text: &str, max: usize) -> String {
    text.chars().map(|ch| if ch.is_control() { ' ' } else { ch }).take(max).collect()
}

/// `text` with its line breaks kept, every other control character replaced
/// by a blank, and at most `max` characters.
fn keep_lines(text: &str, max: usize) -> String {
    text.chars().map(|ch| if ch.is_control() && ch != '\n' { ' ' } else { ch }).take(max).collect()
}

#[cfg(test)]
mod client_log_tests {
    use super::{admit, keep_lines, one_line, MAX_REPORTS_PER_MINUTE};

    #[test]
    fn one_line_keeps_a_report_on_its_own_line() {
        assert_eq!(
            one_line(
                "first
second
	third",
                100
            ),
            "first second  third"
        );
        assert_eq!(one_line("abcdef", 3), "abc");
        assert_eq!(one_line("汉字", 1), "汉");
    }

    #[test]
    fn keep_lines_keeps_the_shape_of_a_stack() {
        assert_eq!(
            keep_lines(
                "TypeError: x
    at f\u{1b}[0m",
                100
            ),
            "TypeError: x
    at f [0m"
        );
        assert_eq!(keep_lines("ab\ncd", 3), "ab\n");
    }

    #[test]
    fn reports_are_capped_per_minute() {
        // Minutes far from now and from each other, so this test never meets what a request wrote.
        let first = 1_000_000 * 60;
        assert_eq!(admit(100, first), 100);
        assert_eq!(admit(100, first + 1), MAX_REPORTS_PER_MINUTE as usize - 100);
        assert_eq!(admit(1, first + 2), 0);
        // The next minute starts with a clean slate.
        assert_eq!(
            admit(MAX_REPORTS_PER_MINUTE as usize + 1, first + 60),
            MAX_REPORTS_PER_MINUTE as usize
        );
    }
}
