//! Language-server discovery.
//!
//! Servers are never bundled. We resolve a program from absolute `PATH`
//! entries (plus a few well-known install dirs so a macOS GUI app still finds
//! `~/.cargo/bin`) and refuse anything under the pane root, so a workspace
//! cannot shadow the real binary with a checked-in file of the same name.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub struct Candidate {
    pub program: &'static str,
    pub args: &'static [&'static str],
}

#[derive(Debug, Clone)]
pub struct Resolved {
    pub program: PathBuf,
    pub args: Vec<String>,
}

pub fn candidates(language: &str) -> Option<&'static [Candidate]> {
    static RUST: &[Candidate] = &[Candidate { program: "rust-analyzer", args: &[] }];
    static TS: &[Candidate] = &[
        Candidate { program: "vtsls", args: &["--stdio"] },
        Candidate { program: "typescript-language-server", args: &["--stdio"] },
    ];
    static PY: &[Candidate] = &[
        Candidate { program: "pyright-langserver", args: &["--stdio"] },
        Candidate { program: "pylsp", args: &[] },
    ];
    static GO: &[Candidate] = &[Candidate { program: "gopls", args: &[] }];

    match language {
        "rust" => Some(RUST),
        "typescript" | "javascript" => Some(TS),
        "python" => Some(PY),
        "go" => Some(GO),
        // C/C++ stays opt-in and has no settings UI yet.
        _ => None,
    }
}

/// First candidate that resolves on this machine, outside the workspace.
#[must_use]
pub fn resolve(language: &str, root: &Path) -> Option<Resolved> {
    let root = dunce::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    for candidate in candidates(language)? {
        let Some(program) = find_program(candidate.program) else {
            continue;
        };
        let canonical = dunce::canonicalize(&program).unwrap_or_else(|_| program.clone());
        if canonical.starts_with(&root) {
            continue;
        }
        return Some(Resolved {
            program,
            args: candidate.args.iter().map(|arg| (*arg).to_string()).collect(),
        });
    }
    None
}

#[must_use]
pub fn program_hint(language: &str) -> &'static str {
    candidates(language)
        .and_then(|list| list.first())
        .map_or("language server", |candidate| candidate.program)
}

fn find_program(name: &str) -> Option<PathBuf> {
    if name.contains('/') || name.contains('\\') {
        let path = Path::new(name);
        if !path.is_absolute() || !is_executable(path) {
            return None;
        }
        return Some(path.to_path_buf());
    }
    for dir in search_dirs() {
        for candidate in program_names(&dir, name) {
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |dir: PathBuf| {
        if dir.is_absolute() && seen.insert(dir.clone()) {
            dirs.push(dir);
        }
    };

    // The PATH this server was started with comes first. When it names a
    // server, that is the one the user meant: a toolchain picked per shell
    // session or per directory would otherwise lose to whatever the login
    // shell happens to have.
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            push(dir);
        }
    }
    // A GUI-launched macOS app has LaunchServices' minimal PATH. The desktop
    // shell caches the login-shell PATH for direct-argv tabs; reuse it here so
    // ~/.cargo/bin, nvm and npm-global are visible without a terminal.
    #[cfg(target_os = "macos")]
    if let Some(login_path) = crate::platform::terminal_env::direct_command_path() {
        for dir in std::env::split_paths(login_path) {
            push(dir);
        }
    }
    if let Some(home) = dirs::home_dir() {
        push(home.join(".cargo/bin"));
        push(home.join(".local/bin"));
        push(home.join(".volta/bin"));
        push_node_managers(&home, &mut push);
        #[cfg(windows)]
        if let Some(appdata) = std::env::var_os("APPDATA") {
            push(PathBuf::from(appdata).join("npm"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        push(PathBuf::from("/opt/homebrew/bin"));
        push(PathBuf::from("/usr/local/bin"));
    }
    push(PathBuf::from("/usr/local/bin"));
    push(PathBuf::from("/usr/bin"));
    push(PathBuf::from("/bin"));
    dirs
}

/// PATH handed to the language server, so the tools it spawns (cargo, rustc,
/// node) resolve to the same install the server itself came from.
#[must_use]
pub fn environment_path() -> Option<std::ffi::OsString> {
    std::env::join_paths(search_dirs()).ok()
}

fn push_node_managers(home: &Path, push: &mut impl FnMut(PathBuf)) {
    // nvm: ~/.nvm/versions/node/<version>/bin
    let nvm = home.join(".nvm/versions/node");
    if let Ok(entries) = std::fs::read_dir(&nvm) {
        for entry in entries.flatten() {
            push(entry.path().join("bin"));
        }
    }
    // fnm: <data>/fnm/node-versions/<version>/installation/bin
    #[cfg(target_os = "macos")]
    let fnm = home.join("Library/Application Support/fnm/node-versions");
    #[cfg(not(target_os = "macos"))]
    let fnm = home.join(".local/share/fnm/node-versions");
    if let Ok(entries) = std::fs::read_dir(&fnm) {
        for entry in entries.flatten() {
            push(entry.path().join("installation/bin"));
        }
    }
}

#[cfg(windows)]
fn program_names(dir: &Path, name: &str) -> Vec<PathBuf> {
    const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";
    let mut names = vec![dir.join(name)];
    if Path::new(name).extension().is_none() {
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| DEFAULT_PATHEXT.to_string());
        for ext in pathext.split(';').filter(|ext| !ext.is_empty()) {
            names.push(dir.join(format!("{name}{ext}")));
        }
    }
    names
}

#[cfg(not(windows))]
fn program_names(dir: &Path, name: &str) -> Vec<PathBuf> {
    vec![dir.join(name)]
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path).map(|meta| meta.is_file()).unwrap_or(false)
}
