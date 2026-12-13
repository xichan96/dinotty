pub fn extract_tar_gz(data: &[u8], dest: &std::path::Path) -> Result<(), String> {
    use flate2::read::GzDecoder;
    use std::io::Cursor;
    let decoder = GzDecoder::new(Cursor::new(data));
    let mut archive = tar::Archive::new(decoder);
    archive.set_overwrite(false);

    for entry in archive.entries().map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path().map_err(|e| e.to_string())?;
        let raw_name = path.to_string_lossy();
        validate_archive_path(&raw_name, &path, dest)?;
    }

    let decoder2 = GzDecoder::new(Cursor::new(data));
    let mut archive2 = tar::Archive::new(decoder2);
    archive2.unpack(dest).map_err(|e| e.to_string())
}

pub fn extract_zip(data: &[u8], dest: &std::path::Path) -> Result<(), String> {
    use std::io::Cursor;
    let mut archive =
        zip::ZipArchive::new(Cursor::new(data)).map_err(|e| format!("invalid zip: {e}"))?;

    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(|e| format!("zip read error: {e}"))?;
        let raw_name = file.name().map_err(|e| format!("zip read error: {e}"))?.into_owned();
        validate_archive_path(&raw_name, std::path::Path::new(&raw_name), dest)?;
    }

    let mut archive2 =
        zip::ZipArchive::new(Cursor::new(data)).map_err(|e| format!("invalid zip: {e}"))?;
    archive2.extract(dest).map_err(|e| format!("zip extract error: {e}"))
}

fn validate_archive_path(
    raw_name: &str,
    path: &std::path::Path,
    dest: &std::path::Path,
) -> Result<(), String> {
    use std::path::Component;

    if raw_name.trim().is_empty() {
        return Err("archive contains empty path".into());
    }
    if raw_name.starts_with('/') || raw_name.starts_with('\\') {
        return Err("archive contains absolute path".into());
    }
    if has_windows_drive_prefix(raw_name) {
        return Err("archive contains Windows drive path".into());
    }
    if raw_name.contains('\\') {
        return Err("archive contains Windows-style path separator".into());
    }
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(component, Component::ParentDir | Component::RootDir | Component::Prefix(_))
        })
    {
        return Err("archive contains path traversal or absolute path".into());
    }

    let outpath = dest.join(path);
    if !outpath.starts_with(dest) {
        return Err("archive entry escapes destination".into());
    }

    Ok(())
}

fn has_windows_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

#[cfg(test)]
#[path = "archive_tests.rs"]
mod tests;
