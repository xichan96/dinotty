//! File, upload, download and directory-picker commands.

use base64::Engine;
use serde::Deserialize;

use super::embedded_http_port;
use super::net::FetchResponse;

#[derive(Deserialize)]
pub(crate) struct UploadFile {
    name: String,
    path: String,
    data: String, // base64-encoded
}

#[tauri::command]
pub(crate) async fn tauri_read_file(path: String) -> Result<String, String> {
    let bytes = tokio::fs::read(&path).await.map_err(|e| format!("read {path}: {e}"))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(&bytes))
}

#[tauri::command]
pub(crate) async fn tauri_download(
    url: String,
    filename: String,
    headers: Vec<(String, String)>,
) -> Result<(), String> {
    let client = reqwest::Client::new();
    let mut req = client.get(&url);
    for (k, v) in headers {
        req = req.header(k, v);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;

    let dialog =
        rfd::AsyncFileDialog::new().set_title("Save File").set_file_name(&filename).save_file();
    let file = dialog.await.ok_or("cancelled")?;
    tokio::fs::write(file.path(), &bytes).await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn tauri_save_text(filename: String, content: String) -> Result<(), String> {
    let dialog =
        rfd::AsyncFileDialog::new().set_title("Save File").set_file_name(&filename).save_file();
    let file = dialog.await.ok_or("cancelled")?;
    tokio::fs::write(file.path(), content.as_bytes()).await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn pick_upload_dir() -> Option<String> {
    rfd::AsyncFileDialog::new()
        .pick_folder()
        .await
        .map(|folder| folder.path().to_string_lossy().into_owned())
}

#[tauri::command]
pub(crate) async fn pick_workspace_dir(base: Option<String>) -> Option<String> {
    let mut dialog = rfd::AsyncFileDialog::new();
    let resolved = base
        .and_then(|base| {
            if let Some(rest) = base.strip_prefix("~/") {
                std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(rest))
            } else if base == "~" {
                std::env::var_os("HOME").map(std::path::PathBuf::from)
            } else {
                Some(std::path::PathBuf::from(base))
            }
        })
        .and_then(|path| path.canonicalize().ok().map(|c| dunce::simplified(&c).to_path_buf()))
        .filter(|path| path.is_dir())
        .or_else(|| {
            std::env::var_os("HOME").map(std::path::PathBuf::from).filter(|path| path.is_dir())
        });
    if let Some(dir) = resolved {
        dialog = dialog.set_directory(dir);
    }
    dialog
        .pick_folder()
        .await
        .map(|folder| dunce::simplified(folder.path()).to_string_lossy().into_owned())
}

#[tauri::command]
pub(crate) async fn tauri_upload(
    pane_id: String,
    dir: String,
    files: Vec<UploadFile>,
    cwd: Option<String>,
    token: Option<String>,
) -> Result<FetchResponse, String> {
    let port = embedded_http_port();
    let mut url = format!(
        "http://127.0.0.1:{port}/api/workspace/upload?pane_id={}&dir={}",
        urlencoding::encode(&pane_id),
        urlencoding::encode(&dir),
    );
    if let Some(c) = cwd.as_deref().filter(|c| !c.is_empty()) {
        url.push_str("&cwd=");
        url.push_str(&urlencoding::encode(c));
    }

    let client = reqwest::Client::new();
    let mut form = reqwest::multipart::Form::new();

    for f in &files {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&f.data)
            .map_err(|e| format!("base64 decode error for {}: {e}", f.name))?;
        let file_part = reqwest::multipart::Part::bytes(bytes)
            .file_name(f.name.clone())
            .mime_str("application/octet-stream")
            .map_err(|e| e.to_string())?;
        // path must precede file: backend reads fields in order and pairs
        // each path with the next file field.
        form = form.text("path", f.path.clone());
        form = form.part("file", file_part);
    }

    let mut req = client.post(&url).multipart(form);
    if let Some(t) = token {
        req = req.header("Authorization", format!("Bearer {t}"));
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
