use axum::Json;
use axum::{
    body::Body,
    extract::{Path, State as AxumState},
    http::{header, Response, StatusCode},
    response::IntoResponse,
};

use dinotty_server::platform::process::CommandNoWindowExt;

use super::state::{AppState, GitInfo};
use super::StaticFiles;

pub async fn static_handler(Path(path): Path<String>) -> impl IntoResponse {
    let lookup = format!("assets/{path}");
    match StaticFiles::get(&lookup) {
        Some(content) => {
            let mime = mime_guess::from_path(&lookup).first_or_octet_stream();
            let mut response = Response::new(Body::from(content.data.into_owned()));
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                axum::http::HeaderValue::from_str(mime.as_ref()).unwrap_or_else(|_| {
                    axum::http::HeaderValue::from_static("application/octet-stream")
                }),
            );
            response
        }
        None => not_found(),
    }
}

pub async fn index() -> axum::response::Response {
    let Some(content) = StaticFiles::get("index.html") else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "index.html missing from frontend/dist")
            .into_response();
    };
    let html = String::from_utf8_lossy(&content.data);
    (
        [(header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"))],
        axum::response::Html(html.to_string()),
    )
        .into_response()
}

pub async fn sw_handler() -> impl IntoResponse {
    match StaticFiles::get("sw.js") {
        Some(content) => {
            let mut response = Response::new(Body::from(content.data.into_owned()));
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                axum::http::HeaderValue::from_static("text/javascript; charset=utf-8"),
            );
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-cache"));
            response
                .headers_mut()
                .insert("Service-Worker-Allowed", axum::http::HeaderValue::from_static("/"));
            response
        }
        None => not_found(),
    }
}

pub async fn icon_handler(Path(path): Path<String>) -> impl IntoResponse {
    let lookup = format!("icons/{path}");
    match StaticFiles::get(&lookup) {
        Some(content) => {
            let mime = mime_guess::from_path(&lookup).first_or_octet_stream();
            let mut response = Response::new(Body::from(content.data.into_owned()));
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                axum::http::HeaderValue::from_str(mime.as_ref()).unwrap_or_else(|_| {
                    axum::http::HeaderValue::from_static("application/octet-stream")
                }),
            );
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static("public, max-age=86400"),
            );
            response
        }
        None => not_found(),
    }
}

pub async fn manifest_handler() -> impl IntoResponse {
    match StaticFiles::get("manifest.json") {
        Some(content) => {
            let mut response = Response::new(Body::from(content.data.into_owned()));
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                axum::http::HeaderValue::from_static("application/json"),
            );
            response
        }
        None => not_found(),
    }
}

fn not_found() -> Response<Body> {
    let mut response = Response::new(Body::from("not found"));
    *response.status_mut() = StatusCode::NOT_FOUND;
    response
}

pub fn generate_random_token() -> String {
    use rand::RngExt;
    let mut rng = rand::rng();
    let bytes: Vec<u8> = (0..32).map(|_| rng.random::<u8>()).collect();
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
        s
    })
}

pub fn read_git_info() -> GitInfo {
    let version = env!("CARGO_PKG_VERSION").to_string();

    let mut command = std::process::Command::new("git");
    let repo_url = command
        .no_window()
        .args(["remote", "get-url", "origin"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map_or_else(String::default, |o| {
            let url = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if url.starts_with("git@") {
                url.replace(':', "/")
                    .replace("git@", "https://")
                    .trim_end_matches(".git")
                    .to_string()
            } else {
                url.trim_end_matches(".git").to_string()
            }
        });

    GitInfo { version, repo_url }
}

pub async fn server_info(
    AxumState(state): AxumState<AppState>,
) -> Json<dinotty_server::api::info::InfoResponse> {
    // Shared with the standalone binary's copy so the two cannot drift; see
    // `dinotty_server::api::info` for why `settings_version` is in the payload.
    Json(dinotty_server::api::info::info_payload(
        state.port,
        &state.git_info.version,
        &state.git_info.repo_url,
    ))
}
