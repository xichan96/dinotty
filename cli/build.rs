//! Embed the repository's `skills/dinotty` package in the CLI binary.
//!
//! `dinotty skill install` must work offline and from `cargo install --path
//! cli`, so the skill files are compiled in instead of being read from a
//! checkout at runtime.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

type BuildResult<T> = Result<T, Box<dyn std::error::Error>>;

fn main() -> BuildResult<()> {
    let manifest_dir = env_path("CARGO_MANIFEST_DIR")?;
    let skill_root = manifest_dir.join("../skills/dinotty");
    println!("cargo:rerun-if-changed={}", skill_root.display());

    let mut files = Vec::new();
    collect_files(&skill_root, &skill_root, &mut files);
    files.sort();

    let mut generated = String::from("pub(crate) const SKILL_FILES: &[(&str, &[u8])] = &[\n");
    for path in &files {
        let relative = path.to_string_lossy().replace('\\', "/");
        println!("cargo:rerun-if-changed={}", skill_root.join(path).display());
        writeln!(
            generated,
            "    ({relative:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../skills/dinotty/{relative}\"))),"
        )?;
    }
    generated.push_str("];\n");

    let out_dir = env_path("OUT_DIR")?;
    fs::write(out_dir.join("skill_assets.rs"), generated)?;
    Ok(())
}

fn env_path(name: &str) -> BuildResult<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{name} is unset")).into())
}

fn collect_files(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // Never embed the installer's own manifest, even if someone installed
        // into the repository's skill directory.
        if path.file_name().and_then(|name| name.to_str()) == Some(".dinotty-managed.json") {
            continue;
        }
        if path.is_dir() {
            collect_files(root, &path, files);
        } else if path.is_file() {
            if let Ok(relative) = path.strip_prefix(root) {
                files.push(relative.to_path_buf());
            }
        }
    }
}
