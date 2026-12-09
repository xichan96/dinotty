//! Network-facing commands: embedded-server origin and the HTTP fetch proxy.

use reqwest::Method;
use serde::Serialize;

use super::embedded_http_port;

#[derive(Serialize)]
pub(crate) struct FetchResponse {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: String,
}

#[tauri::command]
pub(crate) async fn tauri_fetch(
    url: String,
    method: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> Result<FetchResponse, String> {
    let client = reqwest::Client::new();
    let method: Method = method.parse().map_err(|_| "invalid method")?;
    let mut req = client.request(method, &url);
    for (k, v) in headers {
        req = req.header(k, v);
    }
    if let Some(b) = body {
        req = req.body(b);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let headers: Vec<(String, String)> = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
        .collect();
    let body = resp.text().await.map_err(|e| e.to_string())?;
    Ok(FetchResponse { status, headers, body })
}

#[tauri::command]
pub(crate) fn embedded_http_origin() -> String {
    let port = embedded_http_port();
    format!("http://127.0.0.1:{port}")
}
