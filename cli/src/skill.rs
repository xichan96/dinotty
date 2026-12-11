//! Install the bundled Agent Skills package into agent skill directories.
//!
//! The package is embedded at build time (`build.rs`), so `dinotty skill`
//! works offline and for `cargo install --path cli`. Installation is opt-in and
//! local: it never touches the Dinotty server.
//!
//! Targets are agent-neutral. `agents` is the interoperable
//! `~/.agents/skills/dinotty` alias; the other rows are the user-level
//! directories used by individual agents. See `skills/README.md`.

use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path, PathBuf};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use serde::{Deserialize, Serialize};

use crate::error::CliError;

include!(concat!(env!("OUT_DIR"), "/skill_assets.rs"));

const MANIFEST_NAME: &str = ".dinotty-managed.json";

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillStatus {
    pub package_version: String,
    pub agents: Vec<AgentSkillStatus>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSkillStatus {
    pub id: String,
    pub label: String,
    pub path: String,
    pub detected: bool,
    pub state: SkillState,
    pub files: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SkillState {
    Missing,
    Current,
    Update,
    Modified,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInstallReport {
    pub results: Vec<SkillInstallResult>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInstallResult {
    pub id: String,
    pub path: String,
    pub state: SkillState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Copy)]
struct AgentTarget {
    id: &'static str,
    label: &'static str,
    /// Path segments below the home directory, starting at the skill folder.
    path: &'static [&'static str],
    /// Agent config directory that marks the agent as present. Empty means the
    /// target is always offered.
    detect: &'static [&'static str],
}

const AGENTS: &[AgentTarget] = &[
    AgentTarget {
        id: "agents",
        label: "Shared (.agents)",
        path: &[".agents", "skills", "dinotty"],
        detect: &[],
    },
    AgentTarget {
        id: "claude",
        label: "Claude Code",
        path: &[".claude", "skills", "dinotty"],
        detect: &[".claude"],
    },
    AgentTarget {
        id: "codex",
        label: "Codex (legacy ~/.codex)",
        path: &[".codex", "skills", "dinotty"],
        detect: &[".codex"],
    },
    AgentTarget {
        id: "gemini",
        label: "Gemini CLI",
        path: &[".gemini", "skills", "dinotty"],
        detect: &[".gemini"],
    },
    AgentTarget {
        id: "copilot",
        label: "GitHub Copilot",
        path: &[".copilot", "skills", "dinotty"],
        detect: &[".copilot"],
    },
    AgentTarget {
        id: "cursor",
        label: "Cursor",
        path: &[".cursor", "skills", "dinotty"],
        detect: &[".cursor"],
    },
    AgentTarget {
        id: "opencode",
        label: "OpenCode",
        path: &[".config", "opencode", "skills", "dinotty"],
        detect: &[".config", "opencode"],
    },
    AgentTarget {
        id: "windsurf",
        label: "Windsurf",
        path: &[".codeium", "windsurf", "skills", "dinotty"],
        detect: &[".codeium", "windsurf"],
    },
    AgentTarget {
        id: "cline",
        label: "Cline",
        path: &[".cline", "skills", "dinotty"],
        detect: &[".cline"],
    },
    AgentTarget {
        id: "kiro",
        label: "Kiro",
        path: &[".kiro", "skills", "dinotty"],
        detect: &[".kiro"],
    },
];

#[derive(Serialize, Deserialize)]
struct Manifest {
    version: String,
    files: BTreeMap<String, String>,
}

/// Print every known target and its install state.
pub fn status(json: bool) -> Result<(), CliError> {
    let home = home_dir()?;
    let status = SkillStatus {
        package_version: env!("CARGO_PKG_VERSION").to_string(),
        agents: AGENTS.iter().map(|agent| status_for(agent, &home)).collect(),
    };
    if json {
        print_json(&status)
    } else {
        println!("dinotty skill {}", status.package_version);
        for agent in &status.agents {
            println!("{:<10} {:<9} {}", agent.id, state_label(agent.state), agent.path);
        }
        Ok(())
    }
}

/// Install the package into the requested agent directories.
///
/// With no `--agent`, the interoperable `agents` target is used. `dir`
/// overrides the target entirely and conflicts with `--agent`.
pub fn install(
    agents: &[String],
    dir: Option<&Path>,
    force: bool,
    json: bool,
) -> Result<(), CliError> {
    let targets = resolve_targets(agents, dir)?;
    let mut results = Vec::with_capacity(targets.len());
    for (id, path) in targets {
        let result = match install_to(&path, force) {
            Ok(state) => SkillInstallResult { id, path: path_string(&path), state, error: None },
            Err(error) => SkillInstallResult {
                id,
                path: path_string(&path),
                state: state_of(&path),
                error: Some(error),
            },
        };
        results.push(result);
    }

    let report = SkillInstallReport { results };
    if json {
        print_json(&report)?;
    } else {
        for result in &report.results {
            match &result.error {
                Some(error) => println!("{:<10} error: {error}", result.id),
                None => {
                    println!("{:<10} {:<9} {}", result.id, state_label(result.state), result.path);
                }
            }
        }
    }

    if report.results.iter().any(|result| result.error.is_some()) {
        Err(CliError::runtime(
            "SKILL_INSTALL_FAILED",
            "one or more skill targets could not be installed",
        ))
    } else {
        Ok(())
    }
}

fn resolve_targets(
    agents: &[String],
    dir: Option<&Path>,
) -> Result<Vec<(String, PathBuf)>, CliError> {
    if let Some(dir) = dir {
        if !agents.is_empty() {
            return Err(CliError::usage("--dir cannot be combined with --agent"));
        }
        if !dir.is_absolute() {
            return Err(CliError::usage(format!("--dir must be absolute: {}", dir.display())));
        }
        return Ok(vec![("custom".to_string(), dir.to_path_buf())]);
    }

    let home = home_dir()?;
    let wanted: Vec<&str> = if agents.is_empty() {
        vec!["agents"]
    } else {
        agents.iter().map(String::as_str).collect()
    };

    let mut targets = Vec::with_capacity(wanted.len());
    for id in wanted {
        let Some(agent) = AGENTS.iter().find(|agent| agent.id == id) else {
            return Err(CliError::usage(format!(
                "unknown agent {id:?}; known agents: {}",
                AGENTS.iter().map(|agent| agent.id).collect::<Vec<_>>().join(", ")
            )));
        };
        let path = agent.path.iter().fold(home.clone(), |path, segment| path.join(segment));
        targets.push((agent.id.to_string(), path));
    }
    Ok(targets)
}

fn status_for(agent: &AgentTarget, home: &Path) -> AgentSkillStatus {
    let path = agent.path.iter().fold(home.to_path_buf(), |path, segment| path.join(segment));
    let config = agent.detect.iter().fold(home.to_path_buf(), |path, segment| path.join(segment));
    AgentSkillStatus {
        id: agent.id.to_string(),
        label: agent.label.to_string(),
        path: path_string(&path),
        detected: agent.detect.is_empty() || config.exists() || path.exists(),
        state: state_of(&path),
        files: SKILL_FILES.len(),
    }
}

fn state_of(path: &Path) -> SkillState {
    if !path.exists() {
        return SkillState::Missing;
    }
    if !path.is_dir() {
        return SkillState::Modified;
    }

    let manifest = read_manifest(path);
    let mut missing = false;
    let mut modified = false;
    let mut outdated = false;
    for (relative, embedded) in SKILL_FILES {
        match std::fs::read(path.join(relative)) {
            Ok(bytes) if bytes == *embedded => {}
            Ok(bytes) => {
                let managed = manifest
                    .as_ref()
                    .and_then(|manifest| manifest.files.get(*relative))
                    .is_some_and(|digest| *digest == digest_bytes(&bytes));
                if managed {
                    outdated = true;
                } else {
                    modified = true;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => missing = true,
            Err(_) => modified = true,
        }
    }

    let stale = manifest.as_ref().is_some_and(|manifest| {
        let current: HashSet<&str> = SKILL_FILES.iter().map(|(relative, _)| *relative).collect();
        manifest.files.keys().any(|relative| !current.contains(relative.as_str()))
    });

    if modified {
        SkillState::Modified
    } else if missing || outdated || stale {
        SkillState::Update
    } else {
        SkillState::Current
    }
}

fn install_to(path: &Path, force: bool) -> Result<SkillState, String> {
    let before = state_of(path);
    if before == SkillState::Current && !force {
        return Ok(SkillState::Current);
    }
    if before == SkillState::Modified && !force {
        return Err("local files were modified; rerun with --force to overwrite".into());
    }
    refuse_symlinks(path)?;

    std::fs::create_dir_all(path).map_err(|error| error.to_string())?;
    let old_manifest = read_manifest(path);

    for (relative, bytes) in SKILL_FILES {
        let target = path.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(&target, bytes).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        if relative.starts_with("scripts/") {
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))
                .map_err(|error| error.to_string())?;
        }
    }

    remove_stale_managed_files(path, old_manifest.as_ref());

    let mut files = BTreeMap::new();
    for (relative, bytes) in SKILL_FILES {
        files.insert((*relative).to_string(), digest_bytes(bytes));
    }
    let manifest = Manifest { version: env!("CARGO_PKG_VERSION").to_string(), files };
    let encoded = serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())?;
    std::fs::write(path.join(MANIFEST_NAME), encoded).map_err(|error| error.to_string())?;
    Ok(SkillState::Current)
}

/// A symlinked skill directory is usually a maintainer's link into a checkout;
/// writing through it would edit that checkout. Refuse instead of surprising
/// the user, and let them replace the link with a managed copy.
fn refuse_symlinks(path: &Path) -> Result<(), String> {
    if is_symlink(path) {
        return Err("the skill directory is a symlink; remove it before installing".into());
    }
    for (relative, _) in SKILL_FILES {
        if is_symlink(&path.join(relative)) {
            return Err(format!("{relative} is a symlink; remove it before installing"));
        }
    }
    Ok(())
}

fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
}

fn remove_stale_managed_files(path: &Path, old: Option<&Manifest>) {
    let Some(old) = old else {
        return;
    };
    let current: HashSet<&str> = SKILL_FILES.iter().map(|(relative, _)| *relative).collect();
    for relative in old.files.keys() {
        if current.contains(relative.as_str()) || !is_safe_relative(relative) {
            continue;
        }
        let target = path.join(relative);
        let Ok(bytes) = std::fs::read(&target) else {
            continue;
        };
        if old.files.get(relative).is_some_and(|digest| *digest == digest_bytes(&bytes)) {
            let _ = std::fs::remove_file(target);
        }
    }
}

fn read_manifest(path: &Path) -> Option<Manifest> {
    let bytes = std::fs::read(path.join(MANIFEST_NAME)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn is_safe_relative(raw: &str) -> bool {
    let path = Path::new(raw);
    !raw.is_empty()
        && !path.is_absolute()
        && path.components().all(|component| matches!(component, Component::Normal(_)))
}

fn home_dir() -> Result<PathBuf, CliError> {
    dirs::home_dir()
        .ok_or_else(|| CliError::runtime("HOME_UNAVAILABLE", "cannot determine the home directory"))
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn state_label(state: SkillState) -> &'static str {
    match state {
        SkillState::Missing => "missing",
        SkillState::Current => "current",
        SkillState::Update => "update",
        SkillState::Modified => "modified",
    }
}

fn print_json<T: Serialize>(value: &T) -> Result<(), CliError> {
    let text = serde_json::to_string_pretty(value).map_err(|error| {
        CliError::runtime("INVALID_RESPONSE", format!("cannot serialise skill data: {error}"))
    })?;
    println!("{text}");
    Ok(())
}

/// FNV-1a: change detection for the managed manifest, not a security boundary.
fn digest_bytes(bytes: &[u8]) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
#[path = "skill_tests.rs"]
mod tests;
