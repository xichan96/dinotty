//! Desktop bridge for `dinotty skill`.
//!
//! The CLI owns the Agent Skills package and the install logic (the files are
//! embedded in the sidecar at build time). The desktop only asks it for a
//! report and renders it, so the same rules apply to terminal users and to the
//! Settings UI.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::{Command, Output};
use std::sync::Mutex;
use tauri::State;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SkillState {
    Missing,
    Current,
    Update,
    Modified,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSkillStatus {
    pub id: String,
    pub label: String,
    pub path: String,
    pub detected: bool,
    pub state: SkillState,
    pub files: usize,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSkillStatusReport {
    pub package_version: String,
    pub agents: Vec<AgentSkillStatus>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSkillInstallResult {
    pub id: String,
    pub path: String,
    pub state: SkillState,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSkillInstallReport {
    pub results: Vec<AgentSkillInstallResult>,
}

/// Serializes installs so two windows cannot write the same skill directory at
/// once.
#[derive(Default)]
pub struct AgentSkillController(Mutex<()>);

#[tauri::command]
pub fn agent_skill_status() -> Result<AgentSkillStatusReport, String> {
    let cli = bundled_cli()?;
    let output = run(&cli, &["skill".into(), "status".into(), "--json".into()])?;
    parse_report(&output)
}

#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments and extractors are passed by value by the macro"
)]
pub fn install_agent_skill(
    agents: Vec<String>,
    force: bool,
    controller: State<'_, AgentSkillController>,
) -> Result<AgentSkillInstallReport, String> {
    let _guard = controller.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let cli = bundled_cli()?;
    let args = install_args(&agents, force);
    let output = run(&cli, &args)?;
    // A partial install exits non-zero but still writes a report with one row
    // per target; parse it before treating the exit status as fatal.
    parse_report(&output)
}

fn install_args(agents: &[String], force: bool) -> Vec<String> {
    let mut args = vec!["skill".to_string(), "install".to_string()];
    for agent in agents {
        args.push("--agent".into());
        args.push(agent.clone());
    }
    if force {
        args.push("--force".into());
    }
    args.push("--json".into());
    args
}

fn bundled_cli() -> Result<std::path::PathBuf, String> {
    crate::cli_path::bundled_cli_path()
        .ok_or_else(|| "the bundled dinotty CLI was not found".to_string())
}

fn run(cli: &Path, args: &[String]) -> Result<Output, String> {
    let mut command = Command::new(cli);
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: the sidecar is a console binary, but this call is
        // part of a GUI settings action.
        command.creation_flags(0x0800_0000);
    }
    command.output().map_err(|error| format!("could not run {}: {error}", cli.display()))
}

fn parse_report<T: for<'de> Deserialize<'de>>(output: &Output) -> Result<T, String> {
    serde_json::from_slice(&output.stdout).map_err(|error| describe_failure(output, &error))
}

fn describe_failure(output: &Output, error: &serde_json::Error) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stderr = stderr.trim();
    if stderr.is_empty() {
        format!("invalid skill report: {error}")
    } else {
        format!("invalid skill report: {error}: {stderr}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    #[test]
    fn install_args_forward_each_agent_and_force() {
        assert_eq!(install_args(&[], false), strings(&["skill", "install", "--json"]));
        assert_eq!(
            install_args(&["claude".into(), "agents".into()], true),
            strings(&[
                "skill", "install", "--agent", "claude", "--agent", "agents", "--force", "--json",
            ])
        );
    }

    #[test]
    fn status_report_matches_the_cli_json() {
        let report: AgentSkillStatusReport = serde_json::from_slice(
            br#"{"packageVersion":"0.32.8","agents":[{"id":"agents","label":"Shared","path":"/h/.agents/skills/dinotty","detected":true,"state":"missing","files":11}]}"#,
        )
        .unwrap();

        assert_eq!(report.package_version, "0.32.8");
        assert_eq!(report.agents[0].state, SkillState::Missing);
        assert!(report.agents[0].detected);
    }

    #[test]
    fn install_report_keeps_per_agent_errors() {
        let report: AgentSkillInstallReport = serde_json::from_slice(
            br#"{"results":[{"id":"claude","path":"/h","state":"modified","error":"local files were modified"}]}"#,
        )
        .unwrap();

        assert_eq!(report.results[0].state, SkillState::Modified);
        assert_eq!(report.results[0].error.as_deref(), Some("local files were modified"));
    }
}
