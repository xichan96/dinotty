#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]
#![cfg_attr(
    test,
    allow(
        clippy::expect_used,
        clippy::needless_pass_by_value,
        clippy::redundant_closure,
        clippy::redundant_closure_for_method_calls,
        clippy::too_many_lines,
        clippy::uninlined_format_args,
        clippy::unwrap_used
    )
)]

use dinotty_server::session::SessionManager;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};

mod agent_skill;
mod autostart;
mod cli_path;
mod commands;
mod detached_windows;
mod embedded_server;
mod pointer_state;
mod preview_windows;
mod shutdown;
mod tray;
mod update_download;
mod window_actions;
mod window_geometry;
mod window_host;

const BUILT_IN_DEFAULT_PORT: u16 = 8999;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LaunchIntent {
    Interactive,
    Background,
    Server,
    Invalid,
}

impl LaunchIntent {
    fn parse(args: &[String]) -> Self {
        let background_count =
            args.iter().filter(|argument| argument.as_str() == "--background").count();
        let server_count = args.iter().filter(|argument| argument.as_str() == "--server").count();
        match (background_count, server_count) {
            (0, 0) => Self::Interactive,
            (1, 0) => Self::Background,
            (0, 1) => Self::Server,
            _ => Self::Invalid,
        }
    }
}

#[derive(Default)]
struct StartupExitState(AtomicBool);

impl StartupExitState {
    fn exit(&self, app: &AppHandle, code: i32) {
        self.0.store(true, Ordering::SeqCst);
        app.exit(code);
    }

    fn is_exiting(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

fn default_port() -> u16 {
    option_env!("DINOTTY_DEFAULT_PORT")
        .and_then(|s| s.parse().ok())
        .unwrap_or(BUILT_IN_DEFAULT_PORT)
}

#[allow(
    clippy::too_many_lines,
    reason = "process bootstrap keeps argument parsing, server mode and Tauri setup in launch order"
)]
fn main() {
    #[cfg(target_os = "macos")]
    dinotty_server::platform::terminal_env::prime_direct_command_path();
    let _log_guard = dinotty_server::settings::init_logging();

    let args: Vec<String> = std::env::args().collect();
    let launch_intent = LaunchIntent::parse(&args);
    let requested_port = parse_port(&args);
    let port = if requested_port == 0 {
        let port = match default_port() {
            0 => BUILT_IN_DEFAULT_PORT,
            port => port,
        };
        tracing::warn!("Port 0 is not supported; falling back to default port {port}");
        port
    } else {
        requested_port
    };
    commands::set_embedded_http_port(port);

    let manager = Arc::new(SessionManager::new());
    let shell_probe = Arc::new(dinotty_server::platform::shell_probe::ShellProbeService::new());
    if launch_intent == LaunchIntent::Server {
        dinotty_server::session::ledger::boot_sweep();
        let Ok(rt) = tokio::runtime::Runtime::new() else {
            tracing::error!("failed to create tokio runtime for server mode");
            return;
        };
        let mgr = Arc::clone(&manager);
        rt.block_on(async move {
            let listener = embedded_server::bind_listener(port)
                .unwrap_or_else(|e| panic!("failed to bind embedded server on port {port}: {e}"));
            // The reaper must run unconditionally — a bind failure or notifier-registration
            // ordering issue must never suppress it. Notification GC simply no-ops until
            // run_server registers a notifier.
            mgr.start_cleanup_task();
            embedded_server::run_server(listener, mgr, shell_probe).await;
        });
        return;
    }

    let Ok(runtime) = tokio::runtime::Runtime::new() else {
        tracing::error!("failed to create tokio runtime");
        return;
    };
    let _runtime_enter = runtime.enter();

    let mut context = tauri::generate_context!();
    if launch_intent != LaunchIntent::Interactive {
        for window in &mut context.config_mut().app.windows {
            if window.label == "main" {
                window.create = false;
            }
        }
    }

    tauri::Builder::default()
        // Keep one desktop instance so a second launch focuses the hidden/tray window instead
        // of racing the first process for the same port and global shortcut.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            match LaunchIntent::parse(&args) {
                LaunchIntent::Interactive => {
                    tracing::info!("Second interactive Dinotty launch detected");
                    window_actions::request_main_window(app, "second_instance");
                }
                LaunchIntent::Background => {
                    tracing::info!("Secondary background launch ignored");
                }
                LaunchIntent::Server | LaunchIntent::Invalid => {
                    tracing::warn!(?args, "Secondary launch has invalid desktop mode arguments");
                }
            }
        }))
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(manager.clone())
        .manage(shell_probe.clone())
        .manage(autostart::AutostartController::default())
        .manage(cli_path::CliPathController::default())
        .manage(agent_skill::AgentSkillController::default())
        .manage(tray::state::TrayCapabilityState::default())
        .manage(tray::state::TrayMenuState::default())
        .manage(window_actions::MainWindowState::default())
        .manage(detached_windows::DetachedTabWindows::default())
        .manage(preview_windows::PreviewWindows::default())
        .manage(update_download::UpdateDownloadState::default())
        .manage(StartupExitState::default())
        .manage(shutdown::ShutdownCoordinator::new(manager.clone()))
        .setup(move |app| {
            if launch_intent == LaunchIntent::Invalid {
                tracing::error!(?args, "Invalid launch mode: mode flags must appear exactly once");
                app.state::<StartupExitState>().exit(app.handle(), 2);
                return Ok(());
            }
            if launch_intent == LaunchIntent::Background
                && !autostart::background_package_supported()
            {
                tracing::warn!("Background launch is unsupported for this package or location");
                app.state::<StartupExitState>().exit(app.handle(), 0);
                return Ok(());
            }

            #[cfg(target_os = "macos")]
            if launch_intent == LaunchIntent::Background {
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            }

            window_actions::initialize_existing_main_window(app.handle());
            let tray_capability = tray::install_tray(app);
            if launch_intent == LaunchIntent::Background && !tray_capability.is_available() {
                tracing::warn!(
                    "Background launch is exiting because the system tray is unavailable"
                );
                app.state::<StartupExitState>().exit(app.handle(), 0);
                return Ok(());
            }

            dinotty_server::session::ledger::boot_sweep();
            let mgr = Arc::clone(&manager);
            mgr.start_cleanup_task();
            match embedded_server::bind_listener(port) {
                Ok(listener) => {
                    let Ok(local_addr) = listener.local_addr() else {
                        tracing::error!("Bound embedded server listener has no address");
                        return Ok(());
                    };
                    let actual = local_addr.port();
                    // Redundant-by-design: run_server() also sets notify_port from its own
                    // local_addr once its future is first polled. We set it here too — synchronously,
                    // before spawn — so a Tauri `pty_spawn` IPC that fires before the spawned task's
                    // first poll still reads the real port (not 0). Do NOT remove either set.
                    mgr.set_notify_port(actual);
                    tauri::async_runtime::spawn(embedded_server::run_server(
                        listener,
                        mgr,
                        shell_probe.clone(),
                    ));
                    tracing::info!("Desktop mode: embedded server on port {}", actual);
                }
                Err(e) => {
                    tracing::error!(
                        "Failed to bind embedded server on port {}: {}; notifications disabled",
                        port,
                        e
                    );
                }
            }

            // Register global shortcut for Quake-mode toggle (Ctrl+Shift+`)
            if let Err(error) = app.global_shortcut().on_shortcut(
                Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Backquote),
                move |app, _shortcut, event| {
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        if let Err(error) = window_actions::toggle_main_window_checked(app) {
                            tracing::warn!(%error, "global shortcut window toggle failed");
                        }
                    }
                },
            ) {
                tracing::warn!(%error, "global shortcut registration failed");
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            // Detached tab windows have their own lifecycle: closing one
            // returns the tab to the main window and never triggers the quit
            // dialog. Main-window behavior below stays untouched.
            if detached_windows::handle_detached_window_event(window, event) {
                return;
            }
            // Preview windows close like detached ones: no server state to
            // prompt about, so keep the main window's quit dialog out of it.
            if preview_windows::handle_preview_window_event(window, event) {
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.app_handle().state::<shutdown::ShutdownCoordinator>().is_finalizing() {
                    return;
                }
                api.prevent_close();
                let _ = window.emit("window-close-requested", ());
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::pty::pty_spawn,
            commands::pty::pty_write,
            commands::pty::pty_resize,
            commands::pty::pty_claim,
            commands::pty::pty_snapshot_request,
            commands::pty::pty_kill,
            commands::pty::pty_detach,
            commands::net::embedded_http_origin,
            commands::net::tauri_fetch,
            commands::fs::tauri_upload,
            commands::fs::tauri_read_file,
            commands::fs::tauri_download,
            commands::fs::tauri_save_text,
            commands::window::tauri_read_drag_pboard,
            commands::fs::pick_upload_dir,
            commands::fs::pick_workspace_dir,
            update_download::download_update_asset,
            update_download::cancel_update_download,
            update_download::reveal_downloaded_file,
            update_download::open_downloaded_file,
            shutdown::request_desktop_quit,
            shutdown::desktop_quit_ack,
            window_actions::desktop_capabilities,
            window_actions::hide_main_window,
            detached_windows::open_tab_window,
            detached_windows::focus_tab_window,
            detached_windows::list_detached_tab_windows,
            detached_windows::close_tab_window,
            preview_windows::open_preview_window,
            preview_windows::close_preview_window,
            pointer_state::pointer_buttons_down,
            window_actions::open_system_tray_settings,
            autostart::autostart_status,
            autostart::set_autostart,
            cli_path::cli_path_status,
            cli_path::install_cli_path,
            cli_path::prompt_cli_path_once,
            agent_skill::agent_skill_status,
            agent_skill::install_agent_skill,
            commands::window::set_window_title,
            commands::window::reveal_path,
        ])
        .build(context)
        .unwrap_or_else(|error| {
            tracing::error!(%error, "error building tauri application");
            std::process::exit(1)
        })
        .run(move |app_handle, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = &event {
                window_actions::reveal_main_window(app_handle);
            }

            match event {
                tauri::RunEvent::ExitRequested { code, api, .. } => {
                    if code == Some(tauri::RESTART_EXIT_CODE) {
                        return;
                    }
                    if app_handle.state::<StartupExitState>().is_exiting() {
                        return;
                    }
                    let coordinator = app_handle.state::<shutdown::ShutdownCoordinator>();
                    if !coordinator.is_finalizing() {
                        api.prevent_exit();
                        coordinator.request_quit(app_handle, "system");
                    }
                }
                tauri::RunEvent::Exit => {
                    app_handle.state::<shutdown::ShutdownCoordinator>().force_cleanup();
                }
                _ => {}
            }

            #[cfg(not(target_os = "macos"))]
            let _ = app_handle;
        });
}

fn parse_port(args: &[String]) -> u16 {
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" | "-p" => {
                if let Some(v) = args.get(i + 1) {
                    return v.parse().unwrap_or_else(|_| default_port());
                }
            }
            s if s.starts_with("--port=") => {
                return s[7..].parse().unwrap_or_else(|_| default_port());
            }
            _ => {}
        }
        i += 1;
    }
    default_port()
}

#[cfg(test)]
mod launch_tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn launch_intent_is_orthogonal_to_port_arguments() {
        assert_eq!(LaunchIntent::parse(&args(&["dinotty"])), LaunchIntent::Interactive);
        assert_eq!(
            LaunchIntent::parse(&args(&["dinotty", "--background", "--port", "9000"])),
            LaunchIntent::Background
        );
        assert_eq!(
            LaunchIntent::parse(&args(&["dinotty", "-p", "9000", "--server"])),
            LaunchIntent::Server
        );
    }

    #[test]
    fn repeated_or_conflicting_mode_flags_are_invalid() {
        assert_eq!(
            LaunchIntent::parse(&args(&["dinotty", "--background", "--background"])),
            LaunchIntent::Invalid
        );
        assert_eq!(
            LaunchIntent::parse(&args(&["dinotty", "--server", "--server"])),
            LaunchIntent::Invalid
        );
        assert_eq!(
            LaunchIntent::parse(&args(&["dinotty", "--background", "--server"])),
            LaunchIntent::Invalid
        );
    }
}
