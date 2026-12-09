#![allow(clippy::too_many_lines)]
use crate::events::BusEvent;
use crate::platform::shell::{self, ShellLaunchKind, ShellSpec};
use crate::session::{
    CloseReason, Session, SessionBackend, SessionManager, SessionStatus, SyncMsg, SyncState,
};
use crate::vt_screen::VirtualScreen;
use portable_pty::{Child, CommandBuilder, NativePtySystem, PtySize, PtySystem};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use tracing::{error, info, warn};

#[derive(Clone, Debug)]
pub enum LaunchCwd {
    Host(PathBuf),
}

struct PendingSpawn<'a> {
    child: Option<Box<dyn Child + Send + Sync>>,
    pane_id: &'a str,
    pid: Option<u32>,
    pgid: Option<u32>,
    armed: bool,
}

impl<'a> PendingSpawn<'a> {
    fn new(child: Box<dyn Child + Send + Sync>, pane_id: &'a str) -> Self {
        let process_id = child.process_id();
        let process_group = process_id.and_then(crate::session::ledger::process_group_id);
        Self { child: Some(child), pane_id, pid: process_id, pgid: process_group, armed: true }
    }

    fn take_child(&mut self) -> Result<Box<dyn Child + Send + Sync>, String> {
        self.child.take().ok_or_else(|| "pending spawn child is missing".to_string())
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for PendingSpawn<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }

        warn!(pane_id = self.pane_id, pid = ?self.pid, "Rolling back unregistered PTY spawn");
        #[cfg(unix)]
        if let Some(pgid) = self.pgid.and_then(|pgid| i32::try_from(pgid).ok()) {
            unsafe {
                libc::killpg(pgid, libc::SIGTERM);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            unsafe {
                libc::killpg(pgid, libc::SIGKILL);
            }
        }
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Err(error) = crate::session::ledger::remove_entry(self.pane_id) {
            warn!(pane_id = self.pane_id, %error, "Failed to remove rolled-back spawn from PID ledger");
        }
    }
}

/// Broadcast task: 转发 PTY/SSH 输出到所有客户端
/// 与传输无关，可被 Local 和 SSH 后端共用
pub async fn broadcast_task(session: Arc<Session>, pane_id: String, manager: Arc<SessionManager>) {
    info!("Broadcast task started, pane={}", pane_id);
    let Some(mut output_rx) =
        session.output_rx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
    else {
        error!("Broadcast task: output_rx already taken, pane={}", pane_id);
        return;
    };

    let sync_timeout = std::time::Duration::from_millis(500);
    let mut sync_started_at: Option<std::time::Instant> = None;
    let mut utf8_tail: Vec<u8> = Vec::new();

    // Watchdog timer: force-flush the sync buffer if the PTY goes silent
    // mid-sync-mode. Without this, the timeout check below only fires when
    // output_rx.recv() returns a new message — a silent PTY (e.g. Claude
    // Code waiting on an API response mid-redraw) leaves sync mode active
    // forever, buffering all subsequent output and freezing the client
    // until a manual refresh. Polling every 100ms is cheap and well below
    // the 500ms timeout threshold.
    let mut sync_watch = tokio::time::interval(std::time::Duration::from_millis(100));
    sync_watch.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // Discard the immediate first tick so we don't check before any PTY
    // output has had a chance to arrive.
    let _ = sync_watch.tick().await;

    loop {
        tokio::select! {
            msg = output_rx.recv() => {
                let Some(first) = msg else { break };
                if session.is_exited() {
                    break;
                }

                let mut batch = first;
                while let Ok(data) = output_rx.try_recv() {
                    batch.extend_from_slice(&data);
                }

                if session.is_sync_active() {
                    if let Some(started) = sync_started_at {
                        if started.elapsed() > sync_timeout {
                            tracing::warn!(
                                "Sync mode timeout ({}ms), force-flushing, pane={}",
                                started.elapsed().as_millis(),
                                pane_id
                            );
                            session.set_sync_mode(false);
                            sync_started_at = None;
                        }
                    } else {
                        sync_started_at = Some(std::time::Instant::now());
                    }
                } else {
                    sync_started_at = None;
                }

                let results: Vec<crate::session::PendingCommandResult> = {
                    let mut pending = session
                        .pending_results
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    std::mem::take(&mut *pending)
                };
                for result in results {
                    manager.event_bus.publish(BusEvent::CommandFinished {
                        pane_id: pane_id.clone(),
                        command: String::new(),
                        exit_code: result.exit_code,
                        duration_ms: result.duration_ms,
                        stdout: result.stdout,
                        method: result.method.clone(),
                    });
                    manager.broadcast_sync(&SyncMsg::CommandFinished {
                        pane_id: pane_id.clone(),
                        command: String::new(),
                        exit_code: result.exit_code,
                        duration_ms: result.duration_ms,
                        stdout: String::new(),
                        method: result.method,
                    });
                }

                utf8_tail.extend_from_slice(&batch);
                let valid_up_to = match std::str::from_utf8(&utf8_tail) {
                    Ok(s) => {
                        session.broadcast(s);
                        utf8_tail.clear();
                        continue;
                    }
                    Err(e) => e.valid_up_to(),
                };
                if valid_up_to > 0 {
                    let s = unsafe { std::str::from_utf8_unchecked(&utf8_tail[..valid_up_to]) };
                    session.broadcast(s);
                }
                utf8_tail.drain(..valid_up_to);
                if utf8_tail.len() > 3 {
                    session.broadcast("\u{FFFD}");
                    utf8_tail.clear();
                }
            }
            _ = sync_watch.tick() => {
                if session.is_exited() {
                    break;
                }
                // PTY-silent watchdog: if sync mode is still active past the
                // timeout with no new output, force-flush so the client
                // unblocks. This is the path that was missing before.
                if session.is_sync_active() {
                    if let Some(started) = sync_started_at {
                        if started.elapsed() > sync_timeout {
                            tracing::warn!(
                                "Sync mode timeout ({}ms, PTY silent), force-flushing, pane={}",
                                started.elapsed().as_millis(),
                                pane_id
                            );
                            session.set_sync_mode(false);
                            sync_started_at = None;
                        }
                    }
                } else {
                    sync_started_at = None;
                }
            }
        }
    }
    info!("Broadcast task exited, pane={}", pane_id);
}

fn cleanup_exited_pty_session(
    session: &Arc<Session>,
    pane_id: &str,
    manager: &Arc<SessionManager>,
    exit_code: Option<i32>,
) {
    manager.close_session_for_session(pane_id, session, CloseReason::NaturalExit, false, exit_code);
}

fn notify_url_for(port: u16) -> Option<String> {
    (port != 0).then(|| format!("http://127.0.0.1:{port}"))
}

/// Create a new PTY session and register it with the session manager.
///
/// # Errors
/// Returns `Err` if the PTY cannot be opened, the shell cannot be spawned,
/// or the reader/writer cannot be obtained.
///
/// # Panics
/// Panics if the internal mutex is poisoned in the PTY reader task.
pub fn create_session(
    manager: &Arc<SessionManager>,
    pane_id: &str,
    tab_id: Option<&str>,
    tauri_on_exit: Option<crate::session::TauriOnExit>,
    cwd: Option<LaunchCwd>,
    argv: Option<Vec<String>>,
    shell_spec: Option<ShellSpec>,
) -> Result<(Arc<Session>, String), String> {
    if argv.as_ref().is_some_and(Vec::is_empty) {
        return Err("argv must be non-empty when provided".to_string());
    }
    let reservation = manager.reserve_session(pane_id)?;

    let pty_system = NativePtySystem::default();
    let pair = pty_system
        .openpty(PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 })
        .map_err(|e| e.to_string())?;

    #[allow(clippy::single_match_else)]
    let home_path = shell::home_dir();
    let requested_host_cwd = cwd.and_then(|cwd| match cwd {
        LaunchCwd::Host(path) => {
            if path.is_dir() {
                Some(simplify_host_cwd(path))
            } else {
                warn!(cwd = %path.display(), "Requested terminal CWD is unavailable");
                None
            }
        }
    });

    let (mut cmd, shell_type, shell_launch_kind, effective_cwd, host_cwd) = if let Some(argv) = argv
    {
        let effective_cwd = requested_host_cwd.clone().unwrap_or_else(|| home_path.clone());
        let program =
            crate::platform::process::resolve_terminal_program(argv[0].as_ref(), &effective_cwd)?;
        let mut cmd = CommandBuilder::new(program);
        cmd.args(&argv[1..]);
        ensure_command_path(&mut cmd);
        (
            cmd,
            "command".to_string(),
            ShellLaunchKind::Native,
            effective_cwd.clone(),
            Some(effective_cwd),
        )
    } else {
        let mut shell_spec = shell_spec.unwrap_or_else(shell::default_shell);
        let (effective_cwd, host_cwd) = match &shell_spec.launch_kind {
            ShellLaunchKind::Native => {
                let selected = requested_host_cwd.clone().unwrap_or_else(|| home_path.clone());
                (selected.clone(), Some(selected))
            }
            ShellLaunchKind::Wsl { .. } => {
                append_wsl_cwd_args(&mut shell_spec.args, requested_host_cwd.as_deref());
                (
                    requested_host_cwd.clone().unwrap_or_else(|| home_path.clone()),
                    requested_host_cwd.clone(),
                )
            }
        };
        let mut cmd = CommandBuilder::new(&shell_spec.program);
        cmd.args(&shell_spec.args);
        (cmd, shell_spec.shell_type.clone(), shell_spec.launch_kind, effective_cwd, host_cwd)
    };
    for key in claude_session_env_keys_to_strip() {
        cmd.env_remove(&key);
    }
    crate::platform::terminal_env::configure_terminal_environment(&mut cmd);
    cmd.env("DINOTTY_PANE_ID", pane_id);
    cmd.env(
        "DINOTTY_INSTANCE",
        option_env!("DINOTTY_CONFIG_SUFFIX").filter(|suffix| !suffix.is_empty()).unwrap_or("prod"),
    );
    cmd.env_remove("DINOTTY_URL");
    if let Some(url) = notify_url_for(manager.notify_port()) {
        cmd.env("DINOTTY_URL", url);
    }
    if let Some(tid) = tab_id {
        cmd.env("DINOTTY_TAB_ID", tid);
    }
    cmd.cwd(&effective_cwd);

    // Shell-specific hooks depend on HOME-style prompt expansion.
    if matches!(shell_type.as_str(), "zsh" | "bash") {
        let home =
            std::env::var("HOME").unwrap_or_else(|_| home_path.to_string_lossy().into_owned());
        if std::env::var_os("HOME").is_none() {
            cmd.env("HOME", &home);
        }
        match shell_type.as_str() {
            "zsh" => {
                if let Some(zdotdir) = setup_zsh_title_hooks(&home) {
                    cmd.env("ZDOTDIR", &zdotdir);
                }
            }
            "bash" => {
                cmd.env(
                    "PROMPT_COMMAND",
                    r#"history -a; history -r; printf "\033]0;%s@%s:%s\007" "${USER}" "${HOSTNAME%%.*}" "${PWD/#$HOME/~}"; printf "\033]133;A\033\\"; printf "\033]133;D;%d\033\\" $?"#,
                );
                // Inject preexec-like trap for command start detection
                cmd.env("BASH_ENV", r#"trap 'printf "\033]133;B\033\\"' DEBUG"#);
            }
            _ => {}
        }
    }

    let child = pair.slave.spawn_command(cmd).map_err(|e| format!("spawn shell: {e}"))?;
    let mut pending_spawn = PendingSpawn::new(child, pane_id);
    drop(pair.slave);

    if let Some((pid, pgid, proc_start_time)) = pending_spawn.pid.and_then(|pid| {
        Some((pid, pending_spawn.pgid?, crate::session::ledger::process_start_time(pid)?))
    }) {
        if let Err(error) = crate::session::ledger::add_entry(pane_id, pid, pgid, proc_start_time) {
            warn!(pane_id, pid, pgid, %error, "Failed to add spawned PTY to PID ledger; continuing without crash recovery");
        }
    } else {
        warn!(pane_id, pid = ?pending_spawn.pid, "Failed to identify spawned PTY; continuing without crash recovery");
    }

    let reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    let writer: Box<dyn Write + Send> = pair.master.take_writer().map_err(|e| e.to_string())?;

    let initial_cwd = effective_cwd;
    let (resize_tx, resize_rx) = tokio::sync::watch::channel(None);
    let (output_tx, output_rx) = tokio::sync::mpsc::unbounded_channel();
    let registered_child = pending_spawn.take_child()?;

    let session = Arc::new(Session {
        backend: tokio::sync::Mutex::new(SessionBackend::Local {
            writer,
            master: pair.master,
            child: registered_child,
        }),
        ssh_params: None,
        screen: std::sync::Mutex::new(VirtualScreen::new(80, 24)),
        clients: std::sync::Mutex::new(Vec::new()),
        next_client_id: std::sync::atomic::AtomicU64::new(1),
        tauri_client_id: std::sync::Mutex::new(None),
        input_tx: std::sync::Mutex::new(None),
        status: std::sync::Mutex::new(SessionStatus::Connected),
        is_connected: std::sync::atomic::AtomicBool::new(true),
        size: std::sync::Mutex::new((80, 24)),
        size_owner: std::sync::Mutex::new(None),
        resize_gate: tokio::sync::Mutex::new(()),
        exited: std::sync::Mutex::new(false),
        shell_type: shell_type.clone(),
        shell_launch_kind,
        tauri_on_exit: std::sync::Mutex::new(tauri_on_exit),
        cwd_state: std::sync::Mutex::new(crate::session::CwdState {
            cwd: initial_cwd,
            host_cwd,
            sniff_buf: Vec::new(),
        }),
        sync: std::sync::Mutex::new(SyncState::default()),
        #[cfg(test)]
        sync_disable_hook: std::sync::Mutex::new(None),
        resize_tx,
        ssh_cmd_tx: std::sync::Mutex::new(None),
        ssh_handle: tokio::sync::Mutex::new(None),
        sftp_session: std::sync::Mutex::new(None),
        remote_home: std::sync::Mutex::new(None),
        remote_user: std::sync::Mutex::new(None),
        output_tx,
        output_rx: std::sync::Mutex::new(Some(output_rx)),
        pending_results: std::sync::Mutex::new(Vec::new()),
    });
    if !reservation.publish(Arc::clone(&session)) {
        return Err(format!("session already exists for pane {pane_id}"));
    }
    pending_spawn.disarm();

    // Spawn resize debounce task: waits 25ms after last change, then applies.
    // The actual resize runs in spawn_blocking to avoid blocking the tokio worker
    // thread when the screen mutex is held by the PTY reader's feed() call.
    {
        let session_weak = Arc::downgrade(&session);
        tokio::spawn(async move {
            let mut rx = resize_rx;
            loop {
                if rx.changed().await.is_err() {
                    break;
                }
                let pending = *rx.borrow_and_update();
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                let latest = *rx.borrow();
                if latest == pending {
                    if let Some((origin, cols, rows)) = pending {
                        if let Some(session) = session_weak.upgrade() {
                            let _ = tokio::task::spawn_blocking(move || {
                                session.apply_and_broadcast_resize(origin, cols, rows);
                            })
                            .await;
                        } else {
                            break;
                        }
                    }
                }
            }
        });
    }

    // Publish session created event
    manager.event_bus.publish(BusEvent::SessionCreated {
        pane_id: pane_id.to_string(),
        shell_type: shell_type.clone(),
    });

    let session_clone = Arc::clone(&session);
    let pane_id_clone = pane_id.to_string();
    let manager_clone = Arc::clone(manager);

    // ── PTY reader: reads bytes, feeds VTE, extracts results, notifies ──
    // Same architecture as mainstream terminals (Alacritty, Kitty, iTerm2):
    // the reader thread parses directly into screen state. No intermediate channel.
    // The broadcast task reads the latest screen state at its own pace.
    // ConPTY created with PSEUDOCONSOLE_INHERIT_CURSOR (portable-pty 0.9+)
    // emits `CSI 6 n` at startup and refuses to process any input until the
    // terminal answers with a cursor position report. The reader collects
    // replies from the VT parser; a separate task writes them back so the
    // reader never blocks on the backend lock.
    let (reply_tx, mut reply_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    {
        let reply_session = Arc::clone(&session);
        tokio::spawn(async move {
            while let Some(bytes) = reply_rx.recv().await {
                if reply_session.is_exited() {
                    break;
                }
                // Local PTY writes are blocking; keep them off the runtime worker.
                let session = Arc::clone(&reply_session);
                let result =
                    tokio::task::spawn_blocking(move || session.write_input_blocking(&bytes))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()));
                if result.is_err() {
                    break;
                }
            }
        });
    }

    let reader_session = Arc::clone(&session);
    let reader_pane = pane_id.to_string();
    let reader_manager = Arc::clone(manager);
    tokio::task::spawn_blocking(move || {
        let mut reader = reader;
        let mut buf = vec![0u8; 65536]; // 64KB — fewer read() syscalls
        loop {
            match reader.read(&mut buf) {
                Ok(0) => {
                    info!("PTY reader: EOF, pane={}", reader_pane);
                    break;
                }
                Err(e) => {
                    error!("PTY reader: read error: {:?}, pane={}", e, reader_pane);
                    break;
                }
                Ok(n) => {
                    let data = &buf[..n];

                    // CWD sniffing (before lock, uses its own cwd_state lock)
                    reader_session.on_pty_output(data);

                    // Feed to virtual screen + extract command results + collect sync events
                    let feed_result = {
                        let mut screen = reader_session
                            .screen
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            screen.feed(data);
                            let results = screen.drain_command_results();
                            let outputs: Vec<String> =
                                (0..results.len()).map(|_| screen.take_command_output()).collect();
                            let sync = screen.drain_sync_events();
                            let osc = screen.drain_osc_actions();
                            let replies = screen.drain_terminal_replies();
                            (
                                results.into_iter().zip(outputs).collect::<Vec<_>>(),
                                sync,
                                osc,
                                replies,
                            )
                        }))
                    };
                    match feed_result {
                        Ok((command_results, sync_events, osc_actions, replies)) => {
                            // Apply sync transitions before publishing this read to output_tx.
                            // The broadcast task cannot observe these bytes until send() below.
                            for event in sync_events {
                                match event {
                                    crate::vt_screen::SyncEvent::Start => {
                                        reader_session.set_sync_mode(true);
                                    }
                                    crate::vt_screen::SyncEvent::Stop => {
                                        reader_session.set_sync_mode(false);
                                    }
                                }
                            }
                            // Queue command results for broadcast task
                            if !command_results.is_empty() {
                                let mut pending = reader_session
                                    .pending_results
                                    .lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                                for (result, stdout) in command_results {
                                    pending.push(crate::session::PendingCommandResult {
                                        exit_code: result.exit_code,
                                        duration_ms: result.duration_ms,
                                        stdout,
                                        method: result.method,
                                    });
                                }
                            }
                            // OSC 9/777/BEL notification dispatch - after the
                            // screen lock is released above.
                            if !osc_actions.is_empty() {
                                reader_manager.dispatch_osc_actions(&reader_pane, osc_actions);
                            }
                            for reply in replies {
                                let _ = reply_tx.send(reply);
                            }
                        }
                        Err(e) => {
                            let msg = e
                                .downcast_ref::<String>()
                                .map(String::as_str)
                                .or_else(|| e.downcast_ref::<&str>().copied())
                                .unwrap_or("unknown");
                            error!("feed() PANICKED: {}, {}B, pane={}", msg, n, reader_pane);
                        }
                    }

                    // Send raw data for xterm.js rendering
                    let _ = reader_session.output_tx.send(data.to_vec());
                }
            }
        }
        error!("PTY reader exiting, running cleanup, pane={}", reader_pane);
        cleanup_exited_pty_session(&reader_session, &reader_pane, &reader_manager, None);
        info!("PTY exited, session removed: pane={}", reader_pane);
    });

    // On Windows ConPTY may leave the reader blocked after the shell process
    // exits. Poll the child handle so `exit` closes the tab even without EOF.
    {
        let watcher_session = Arc::clone(&session);
        let watcher_manager = Arc::clone(manager);
        let watcher_pane = pane_id.to_string();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_millis(200));
            loop {
                interval.tick().await;
                if watcher_session.is_exited() {
                    break;
                }

                let mut should_stop = false;
                let status = {
                    let mut backend = watcher_session.backend.lock().await;
                    let status = match &mut *backend {
                        SessionBackend::Local { child, .. } => {
                            match child.try_wait() {
                                Ok(Some(status)) => Some(status),
                                Ok(None) => None,
                                Err(e) => {
                                    error!("PTY child watcher: try_wait failed: {e}, pane={watcher_pane}");
                                    should_stop = true;
                                    None
                                }
                            }
                        }
                        SessionBackend::Ssh | SessionBackend::Exited => {
                            should_stop = true;
                            None
                        }
                    };
                    if status.is_some() {
                        *backend = SessionBackend::Exited;
                    }
                    status
                };

                if let Some(status) = status {
                    let exit_code = i32::try_from(status.exit_code()).ok();
                    info!("PTY child exited: status={status:?}, pane={watcher_pane}");
                    cleanup_exited_pty_session(
                        &watcher_session,
                        &watcher_pane,
                        &watcher_manager,
                        exit_code,
                    );
                    break;
                }

                if should_stop {
                    break;
                }
            }
        });
    }

    // ── Broadcast task: forwards raw PTY data + handles commands ──
    // Reads raw PTY bytes from the output channel and broadcasts to clients
    // (WS / Tauri forwarders). Also handles sync timeout and command events
    // that were extracted by the PTY reader during feed().
    //
    // The PTY reader does inline feed() (like mainstream terminals), so VTE
    // parsing and screen updates happen immediately. This task only needs to
    // forward the raw bytes for xterm.js rendering.
    {
        let bcast_session = Arc::clone(&session_clone);
        let bcast_manager = Arc::clone(&manager_clone);
        let bcast_pane = pane_id_clone.clone();
        tokio::spawn(async move {
            broadcast_task(bcast_session, bcast_pane, bcast_manager).await;
        });
    }

    Ok((session, shell_type))
}

fn simplify_host_cwd(path: PathBuf) -> PathBuf {
    let canonical = dunce::canonicalize(&path).unwrap_or(path);
    dunce::simplified(&canonical).to_path_buf()
}

fn append_wsl_cwd_args(args: &mut Vec<String>, host_cwd: Option<&std::path::Path>) {
    args.push("--cd".to_string());
    args.push(host_cwd.map_or_else(|| "~".to_string(), |path| path.to_string_lossy().into_owned()));
}

#[must_use]
pub fn setup_zsh_title_hooks(home: &str) -> Option<std::path::PathBuf> {
    let zdotdir = std::env::temp_dir().join(format!("dinotty_zsh_{}", std::process::id()));
    std::fs::create_dir_all(&zdotdir).ok()?;

    let zshenv = format!(
        r#"[[ -f "{home}/.zshenv" ]] && source "{home}/.zshenv"
"#
    );

    let zshrc = zshrc_contents(home, &zdotdir);

    let zprofile = format!(
        r#"[[ -f "{home}/.zprofile" ]] && source "{home}/.zprofile"
"#
    );

    std::fs::write(zdotdir.join(".zshenv"), zshenv).ok()?;
    std::fs::write(zdotdir.join(".zshrc"), zshrc).ok()?;
    std::fs::write(zdotdir.join(".zprofile"), zprofile).ok()?;
    Some(zdotdir)
}

fn zshrc_contents(home: &str, zdotdir: &std::path::Path) -> String {
    let zdotdir = zdotdir.display();
    format!(
        r#"# dinotty title injection — loaded via ZDOTDIR
# macOS /etc/zshrc may have already derived HISTFILE from this temporary
# ZDOTDIR. Restore only that derived value, without touching a user's custom
# HISTFILE, before loading their startup configuration.
_dinotty_zdotdir="{zdotdir}"
unset ZDOTDIR
if [[ "$HISTFILE" == "$_dinotty_zdotdir/.zsh_history" ]]; then
  HISTFILE="$HOME/.zsh_history"
fi
unset _dinotty_zdotdir

[[ -f "{home}/.zshrc" ]] && source "{home}/.zshrc"

# dinotty: zsh paints the leftover cell before a wrapped double-width glyph as a
# reverse-video block (man zshzle, "Wrapped double-width characters"). Suppress it,
# but never override a value the user set themselves.
if [[ -z "${{zle_highlight[(r)special:*]}}" ]]; then
  zle_highlight+=(special:none)
fi

# Ensure history is saved — fallback if user config doesn't set these
[[ $HISTSIZE -gt 0 ]] || HISTSIZE=10000
[[ $SAVEHIST -gt 0 ]] || SAVEHIST=10000
[[ -n "$HISTFILE" ]] || HISTFILE="$HOME/.zsh_history"
unsetopt INC_APPEND_HISTORY INC_APPEND_HISTORY_TIME
setopt SHARE_HISTORY

function _dinotty_precmd {{
  printf "\033]0;%s@%s:%s\007" "${{USER}}" "${{HOST%%.*}}" "${{PWD/#$HOME/~}}"
  printf "\033]133;A\033\\"
  printf "\033]133;D;%d\033\\" $?
}}

function _dinotty_preexec {{
  printf "\033]0;%s\007" "$1"
  printf "\033]133;B\033\\"
}}

if [[ -z "${{precmd_functions[(r)_dinotty_precmd]}}" ]]; then
  precmd_functions+=(_dinotty_precmd)
fi
if [[ -z "${{preexec_functions[(r)_dinotty_preexec]}}" ]]; then
  preexec_functions+=(_dinotty_preexec)
fi
"#
    )
}

/// Env keys inherited from a parent Claude Code session that must NOT leak into
/// the spawned terminal — otherwise an interactive `claude` inside the terminal
/// treats itself as a child session and never persists its transcript.
pub(crate) fn claude_session_env_keys_to_strip() -> Vec<String> {
    std::env::vars_os()
        .filter_map(|(k, _)| k.into_string().ok())
        .filter(|k| is_claude_session_env_key(k))
        .collect()
}

/// True if `key` is a Claude Code SESSION-scoped env var that must be stripped
/// from spawned child processes (case-insensitive; generic CLAUDE_* like
/// `CLAUDE_CONFIG_DIR` is preserved).
fn is_claude_session_env_key(key: &str) -> bool {
    let ku = key.to_ascii_uppercase();
    ku.starts_with("CLAUDE_CODE_") || ku == "CLAUDECODE" || ku == "CLAUDE_SESSION_ID"
}

/// Augment PATH for direct-argv spawns (createTerminalTab) so commands installed
/// via Homebrew / nvm / pyenv are resolvable even when dinotty itself was launched
/// from a GUI context with a minimal PATH (e.g. `/Applications/Dinotty.app` on
/// macOS, which inherits `PATH=/usr/bin:/bin:/usr/sbin:/sbin` from launchd).
fn ensure_command_path(cmd: &mut CommandBuilder) {
    let current = crate::platform::terminal_env::direct_command_path()
        .map(str::to_owned)
        .or_else(|| cmd.get_env("PATH").map(|value| value.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let extras: &[&str] = if cfg!(target_os = "macos") {
        &["/opt/homebrew/bin", "/usr/local/bin"]
    } else {
        &["/usr/local/bin"]
    };
    cmd.env("PATH", crate::platform::terminal_env::path_with_fallbacks(&current, extras));
}

#[must_use]
pub fn get_shell() -> String {
    shell::default_shell().program
}

#[must_use]
pub fn get_shell_type(shell: &str) -> String {
    shell::shell_type(shell)
}

#[must_use]
pub fn get_shell_args(shell: &str) -> Vec<String> {
    shell::shell_args(shell)
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use super::simplify_host_cwd;
    use super::{append_wsl_cwd_args, is_claude_session_env_key, notify_url_for, zshrc_contents};
    use crate::platform::process::CommandNoWindowExt;

    // Both callers are `#[cfg(unix)]`, so on other targets this helper is
    // compiled but never called. Keeping it compiled (rather than gating it
    // out) also keeps the `zshrc_contents` import above in use.
    #[cfg_attr(not(unix), allow(dead_code))]
    fn run_zshrc(
        home: &std::path::Path,
        zdotdir: &std::path::Path,
        histfile: &std::path::Path,
    ) -> String {
        let script_path = zdotdir.join(".zshrc");
        std::fs::write(&script_path, zshrc_contents(&home.display().to_string(), zdotdir)).unwrap();
        std::fs::write(
            home.join(".zshrc"),
            r#"print -r -- "user_histfile=$HISTFILE"
if (( ${+ZDOTDIR} )); then
  print -r -- "user_zdotdir=set"
else
  print -r -- "user_zdotdir=unset"
fi
"#,
        )
        .unwrap();

        // `no_window` is a no-op off Windows; it is called here because the
        // Windows smoke test scans every `Command::new(` in `src/` and cannot
        // tell that this helper is only reachable from `#[cfg(unix)]` callers.
        let mut command = std::process::Command::new("/bin/zsh");
        command.no_window();
        let output = command
            .args([
                "-f",
                "-c",
                r#"source "$1"
print -r -- "after_histfile=$HISTFILE"
if (( ${+ZDOTDIR} )); then
  print -r -- "after_zdotdir=set"
else
  print -r -- "after_zdotdir=unset"
fi
print -r -- "sharehistory=${options[sharehistory]}"
print -r -- "incappendhistory=${options[incappendhistory]}"
print -r -- "incappendhistorytime=${options[incappendhistorytime]}"
"#,
                "zsh",
                script_path.to_str().unwrap(),
            ])
            .env("HOME", home)
            .env("HISTFILE", histfile)
            .env("ZDOTDIR", zdotdir)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "zsh integration failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    #[test]
    fn builds_notify_url_for_bound_port() {
        assert_eq!(notify_url_for(8999), Some("http://127.0.0.1:8999".to_string()));
        assert_eq!(notify_url_for(0), None);
    }

    #[test]
    fn wsl_cwd_is_always_passed_as_a_separate_argument() {
        let mut default_args = vec!["--distribution".to_string(), "Ubuntu Dev".to_string()];
        append_wsl_cwd_args(&mut default_args, None);
        assert_eq!(default_args, ["--distribution", "Ubuntu Dev", "--cd", "~"]);

        let host_path = std::path::Path::new(r"C:\Work Files\project");
        let mut explicit_args = Vec::new();
        append_wsl_cwd_args(&mut explicit_args, Some(host_path));
        assert_eq!(explicit_args, ["--cd", r"C:\Work Files\project"]);
    }

    #[test]
    fn strips_claude_session_keys_case_insensitive() {
        for k in [
            "CLAUDE_CODE_CHILD_SESSION",
            "claude_code_child_session",
            "CLAUDECODE",
            "claudecode",
            "CLAUDE_SESSION_ID",
            "Claude_Session_Id",
            "CLAUDE_CODE_ENTRYPOINT",
        ] {
            assert!(is_claude_session_env_key(k), "should strip {k}");
        }
    }

    #[test]
    fn preserves_generic_and_dinotty_keys() {
        for k in [
            "CLAUDE_CONFIG_DIR",
            "DINOTTY_PANE_ID",
            "DINOTTY_TAB_ID",
            "PATH",
            "HOME",
            "TERM",
            "CLAUDECODEX",
        ] {
            assert!(!is_claude_session_env_key(k), "should preserve {k}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn local_cwd_is_simplified_before_pty_spawn() {
        let temp = std::env::temp_dir();
        let verbatim = std::path::PathBuf::from(format!(r"\\?\{}", temp.display()));

        let effective = simplify_host_cwd(verbatim);

        assert!(!effective.to_string_lossy().starts_with(r"\\?\"));
        assert_eq!(effective, dunce::canonicalize(temp).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn zsh_integration_restores_only_dinotty_history_and_unsets_zdotdir() {
        if !std::path::Path::new("/bin/zsh").is_file() {
            return;
        }
        let home = tempfile::tempdir().unwrap();
        let zdotdir = tempfile::tempdir().unwrap();
        let dinotty_history = zdotdir.path().join(".zsh_history");

        let output = run_zshrc(home.path(), zdotdir.path(), &dinotty_history);

        assert!(
            output.contains(&format!("user_histfile={}/.zsh_history", home.path().display())),
            "unexpected zsh integration output: {output}"
        );
        assert!(output.contains("user_zdotdir=unset"));
        assert!(output.contains(&format!("after_histfile={}/.zsh_history", home.path().display())));
        assert!(output.contains("after_zdotdir=unset"));
        assert!(output.contains("sharehistory=on"));
        assert!(output.contains("incappendhistory=off"));
        assert!(output.contains("incappendhistorytime=off"));
    }

    #[cfg(unix)]
    #[test]
    fn zsh_integration_preserves_custom_history() {
        if !std::path::Path::new("/bin/zsh").is_file() {
            return;
        }
        let home = tempfile::tempdir().unwrap();
        let zdotdir = tempfile::tempdir().unwrap();
        let custom_history = home.path().join("custom-zsh-history");

        let output = run_zshrc(home.path(), zdotdir.path(), &custom_history);

        assert!(output.contains(&format!("user_histfile={}", custom_history.display())));
        assert!(output.contains(&format!("after_histfile={}", custom_history.display())));
        assert!(output.contains("user_zdotdir=unset"));
    }

    /// End-to-end check of the DSR/CPR path: the child asks for the cursor
    /// position and must receive the terminal's reply through the PTY.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn dsr_query_is_answered_on_the_pty_input() {
        if !std::path::Path::new("/bin/sh").is_file() {
            return;
        }
        let manager = std::sync::Arc::new(crate::session::SessionManager::new());
        let script = r#"stty raw -echo
printf '\033[6n'
reply=$(dd bs=1 count=6 2>/dev/null)
stty sane
if [ "$reply" = "$(printf '\033[1;1R')" ]; then printf 'CPR_OK\n'; else printf 'CPR_BAD\n'; fi
exit 0"#;
        let (session, _) = super::create_session(
            &manager,
            "dsr-reply-pane",
            None,
            None,
            None,
            Some(vec!["/bin/sh".to_string(), "-c".to_string(), script.to_string()]),
            None,
        )
        .expect("create session");

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let screen =
                session.screen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).snapshot();
            if screen.contains("CPR_OK") {
                break;
            }
            assert!(
                !screen.contains("CPR_BAD"),
                "child received a malformed cursor position report: {screen:?}"
            );
            assert!(
                std::time::Instant::now() < deadline,
                "child never received a cursor position report: {screen:?}"
            );
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
}
