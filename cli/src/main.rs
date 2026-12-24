//! `dinotty` - command-line client for a running Dinotty instance.
//!
//! The binary intentionally keeps dependencies small (reqwest + serde +
//! dirs) and routes every command through the same HTTP client, so future
//! commands only need to add a variant to [`args::Command`] and a handler.

#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used))]

mod api;
mod args;
mod commands;
mod config;
mod error;
mod settings;
mod skill;
mod viewer;
mod wait;

use std::io::Read;
use std::process::ExitCode;

use args::{Command, HelpTopic, Invocation};
use config::Config;
use error::CliError;

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let default_pane =
        std::env::var("DINOTTY_PANE_ID").ok().filter(|pane| !pane.trim().is_empty());
    match args::parse_with_default_pane(&raw, default_pane) {
        Ok(Invocation::Version) => {
            println!("dinotty {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Invocation::Help(topic)) => {
            print!("{}", help_text(topic));
            ExitCode::SUCCESS
        }
        Ok(Invocation::Run { options, command }) => {
            let json = options.json;
            if matches!(&command, Command::Wait { .. })
                && args::uses_deprecated_wait_interval(&raw)
            {
                eprintln!(
                    "warning: --interval is deprecated; wait will become event-driven and ignore it"
                );
            }
            match execute(&options, command) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    report(&error, json);
                    ExitCode::from(error.exit_code)
                }
            }
        }
        Err(error) => {
            report(&error, false);
            ExitCode::from(error.exit_code)
        }
    }
}

fn execute(options: &args::GlobalOptions, command: Command) -> Result<(), CliError> {
    match command {
        Command::SkillStatus => skill::status(options.json),
        Command::SkillInstall { agents, dir, force } => {
            skill::install(&agents, dir.as_deref(), force, options.json)
        }
        command => execute_server_command(options, command),
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "one arm per CLI subcommand keeps the dispatch table in a single readable place"
)]
fn execute_server_command(options: &args::GlobalOptions, command: Command) -> Result<(), CliError> {
    let config = Config::from_options(options)?;
    match command {
        Command::SkillStatus | Command::SkillInstall { .. } => {
            unreachable!("skill commands are handled before server configuration")
        }
        Command::ViewerOpen { file } => {
            let pane_id = config.require_pane()?.to_string();
            let http = api::HttpClient::connect(&config)?;
            let response = viewer::open(&http, &pane_id, &file)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("{}", commands::viewer_summary(&response));
            }
        }
        Command::SessionsList => {
            let http = api::HttpClient::connect(&config)?;
            let response = commands::sessions(&http)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                // `/api/sessions` returns `tab_id: null`; enrich the table from
                // `/api/tabs` when it is available.
                let tabs = commands::tabs(&http).ok();
                println!("{}", commands::sessions_summary(&response, tabs.as_ref()));
            }
        }
        Command::TabsList => {
            let http = api::HttpClient::connect(&config)?;
            let response = commands::tabs(&http)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("{}", commands::tabs_summary(&response));
            }
        }
        Command::TabsCreate { cwd, title, env, argv } => {
            let http = api::HttpClient::connect(&config)?;
            let payload =
                commands::tabs_create_payload(cwd.as_deref(), title.as_deref(), &env, &argv)?;
            let response = commands::create_tab(&http, &payload)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("{}", commands::created_tab_summary(&response));
            }
        }
        Command::TabsClose { tab_id } => {
            let http = api::HttpClient::connect(&config)?;
            let response = commands::close_tab(&http, &tab_id)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("Closed tab {tab_id}.");
            }
        }
        Command::TabsRename { tab_id, title } => {
            let http = api::HttpClient::connect(&config)?;
            let response = commands::rename_tab(&http, &tab_id, &title)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("Renamed tab {tab_id} to {title}.");
            }
        }
        Command::TabsSplit { tab_id, pane_id, direction, cwd } => {
            let http = api::HttpClient::connect(&config)?;
            let pane_id = match pane_id {
                Some(pane_id) => pane_id,
                None => commands::tab_pane_id(&http, &tab_id)?,
            };
            let response =
                commands::split_pane(&http, &tab_id, &pane_id, &direction, cwd.as_deref())?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("{}", commands::created_pane_summary(&response, &tab_id));
            }
        }
        Command::TabsActivate { tab_id, pane_id } => {
            let http = api::HttpClient::connect(&config)?;
            let pane_id = match pane_id {
                Some(pane_id) => pane_id,
                None => commands::tab_pane_id(&http, &tab_id)?,
            };
            let response = commands::activate_pane(&http, &tab_id, &pane_id)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("Activated pane {pane_id} (tab {tab_id}).");
            }
        }
        Command::InputSend { pane_id, text, force } => {
            let http = api::HttpClient::connect(&config)?;
            let response = commands::send_input(&http, &pane_id, &text, force)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("{}", commands::input_summary(&pane_id, &text));
            }
        }
        Command::Screen { pane_id } => {
            let http = api::HttpClient::connect(&config)?;
            let response = commands::screen(&http, &pane_id, options.ansi)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                let content = commands::screen_output(&response);
                if !content.is_empty() {
                    print!("{content}");
                    if !content.ends_with('\n') {
                        println!();
                    }
                }
            }
        }
        Command::WorkspaceList { path } => {
            let pane_id = config.require_pane()?.to_string();
            let http = api::HttpClient::connect(&config)?;
            let response = commands::workspace_list(&http, &pane_id, &path)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("{}", commands::workspace_list_summary(&response));
            }
        }
        Command::WorkspaceRead { path } => {
            let pane_id = config.require_pane()?.to_string();
            let http = api::HttpClient::connect(&config)?;
            if options.json {
                let response = commands::workspace_meta(&http, &pane_id, &path)?;
                commands::print_json(&response)?;
            } else {
                let stdout = std::io::stdout();
                let mut lock = stdout.lock();
                commands::workspace_raw(&http, &pane_id, &path, &mut lock)?;
            }
        }
        Command::WorkspaceWrite { path } => {
            let pane_id = config.require_pane()?.to_string();
            let mut content = String::new();
            std::io::stdin().read_to_string(&mut content).map_err(|error| {
                CliError::runtime("IO_ERROR", format!("cannot read stdin: {error}"))
            })?;
            let http = api::HttpClient::connect(&config)?;
            let response = commands::workspace_write(&http, &pane_id, &path, &content)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("Wrote {} bytes to {path}.", content.len());
            }
        }
        Command::WorkspaceGitStatus => {
            let pane_id = config.require_pane()?.to_string();
            let http = api::HttpClient::connect(&config)?;
            let response = commands::workspace_git_status(&http, &pane_id)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("{}", commands::workspace_git_status_summary(&response));
            }
        }
        Command::WorkspaceGitDiff { path } => {
            let pane_id = config.require_pane()?.to_string();
            let http = api::HttpClient::connect(&config)?;
            let response = commands::workspace_git_diff(&http, &pane_id, &path)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("{}", commands::workspace_git_diff_summary(&response));
            }
        }
        Command::Wait { pane_ids, until, timeout, idle_for, run_id, after_seq } => {
            let http = api::HttpClient::connect(&config)?;
            let wait_options = wait::WaitOptions {
                pane_ids,
                until,
                run_id,
                after_seq,
                timeout,
                idle_for,
            };
            match wait::wait_for_event(&http, &wait_options)? {
                wait::WaitOutcome::Event(event) => {
                    if options.json {
                        commands::print_json(&wait::wait_event_json(&event))?;
                    } else {
                        println!("{}", wait::wait_event_summary(&event));
                    }
                }
                wait::WaitOutcome::Timeout { waited } => {
                    if options.json {
                        commands::print_json(&wait::wait_timeout_json(waited))?;
                    } else {
                        println!("{}", wait::wait_timeout_summary(waited));
                    }
                }
            }
        }
        Command::SettingsGet { path, reveal } => {
            let http = api::HttpClient::connect(&config)?;
            let mut settings = settings::get_settings(&http)?;
            if !reveal {
                settings::redact_settings_secrets(&mut settings);
            }
            let path = path.as_deref().unwrap_or("");
            let value = settings::settings_value(&settings, path).ok_or_else(|| {
                CliError::runtime("PATH_NOT_FOUND", format!("settings path not found: {path}"))
                    .with_hint("run `dinotty settings get` to inspect the current settings")
            })?;
            commands::print_json(value)?;
        }
        Command::SettingsSet { path, value } => {
            let http = api::HttpClient::connect(&config)?;
            let mut settings = settings::get_settings(&http)?;
            let value = serde_json::from_str(&value).unwrap_or(serde_json::Value::String(value));
            settings::settings_set_value(&mut settings, &path, value)?;
            settings::prepare_settings_put(&mut settings);
            let response = settings::put_settings(&http, &settings)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("Updated {path}.");
            }
        }
        Command::SettingsPatch { patch } => {
            let text = if patch == "-" {
                let mut text = String::new();
                std::io::stdin().read_to_string(&mut text).map_err(|error| {
                    CliError::runtime("IO_ERROR", format!("cannot read stdin: {error}"))
                })?;
                text
            } else {
                patch
            };
            let patch_value: serde_json::Value = serde_json::from_str(&text)
                .map_err(|error| CliError::usage(format!("invalid JSON patch: {error}")))?;
            if !patch_value.is_object() {
                return Err(CliError::usage("settings patch expects a JSON object"));
            }
            let http = api::HttpClient::connect(&config)?;
            let mut settings = settings::get_settings(&http)?;
            settings::merge_settings_patch(&mut settings, &patch_value);
            settings::prepare_settings_put(&mut settings);
            let response = settings::put_settings(&http, &settings)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("Patched settings.");
            }
        }
        Command::WorkflowAttach { pane_id, agent } => {
            let http = api::HttpClient::connect(&config)?;
            let response = commands::workflow_attach(&http, &pane_id, agent.as_deref())?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("{}", commands::workflow_attach_summary(&response));
            }
        }
        Command::WorkflowWorkerAdd(args) => {
            let http = api::HttpClient::connect(&config)?;
            let response = commands::workflow_worker_add(
                &http,
                &args.run_id,
                &args.title,
                args.agent.as_deref(),
                args.cwd.as_deref(),
                args.background,
                &args.argv,
            )?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("{}", commands::workflow_worker_summary(&response));
            }
        }
        Command::WorkflowSeqAdd { run_id, from, to, kind, text } => {
            let http = api::HttpClient::connect(&config)?;
            let response = commands::workflow_seq_add(&http, &run_id, &from, &to, &kind, &text)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("{}", commands::workflow_seq_summary(&response));
            }
        }
        Command::Signal { kind, note, pane_id } => {
            let http = api::HttpClient::connect(&config)?;
            let response = commands::send_signal(&http, &kind, &note, pane_id.as_deref())?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("{}", commands::signal_summary(&response));
            }
        }
        Command::Notify { body, title, notification_type, pane_id } => {
            let http = api::HttpClient::connect(&config)?;
            let payload = settings::notify_payload(
                &body,
                title.as_deref(),
                &notification_type,
                pane_id.as_deref(),
            );
            let response = settings::post_notify(&http, &payload)?;
            if options.json {
                commands::print_json(&response)?;
            } else {
                println!("{}", settings::notify_summary(&response));
            }
        }
    }
    Ok(())
}

fn report(error: &CliError, json: bool) {
    if json {
        match serde_json::to_string_pretty(&error.to_json()) {
            Ok(rendered) => eprintln!("{rendered}"),
            Err(_) => eprintln!("{error}"),
        }
    } else {
        eprintln!("{error}");
    }
}

const fn help_text(topic: HelpTopic) -> &'static str {
    match topic {
        HelpTopic::General => args::general_help(),
        HelpTopic::Viewer => args::viewer_help(),
        HelpTopic::Sessions => args::sessions_help(),
        HelpTopic::Tabs => args::tabs_help(),
        HelpTopic::Input => args::input_help(),
        HelpTopic::Screen => args::screen_help(),
        HelpTopic::Workspace => args::workspace_help(),
        HelpTopic::Wait => args::wait_help(),
        HelpTopic::Settings => args::settings_help(),
        HelpTopic::Notify => args::notify_help(),
        HelpTopic::Signal => args::signal_help(),
        HelpTopic::Skill => args::skill_help(),
        HelpTopic::Workflow => args::workflow_help(),
    }
}
