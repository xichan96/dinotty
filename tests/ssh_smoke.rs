#![cfg(unix)]

//! SSH sessions against a real `sshd`, driven through a running server the
//! way the frontend drives them.
//!
//! Nothing else in the test suite opens an SSH connection, yet a whole remote
//! terminal passes through one: the handshake, the host-key check,
//! authentication, the PTY request, and the channel that carries the input,
//! the resizes, the output and the files of an SSH workspace. These tests
//! start an unprivileged `sshd` on a loopback port and a server whose home is
//! a temporary directory, then check that path end to end. An upgrade of the
//! SSH stack that changes how it behaves fails here instead of in a user's
//! terminal.
//!
//! The server is given keys generated for the test and accepts only one of
//! them, so no test reads or writes anything under the real `~/.ssh`.

use std::fs;
use std::io::{self, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{header::COOKIE, HeaderValue};
use tokio_tungstenite::tungstenite::Message;

type TestError = Box<dyn std::error::Error + Send + Sync>;
type TestResult<T = ()> = Result<T, TestError>;

/// The address both servers listen on.
const HOST: &str = "127.0.0.1";
/// The token the server is started with.
const TOKEN: &str = "ssh-smoke-token";

type WebSocket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

fn test_error(message: impl Into<String>) -> TestError {
    io::Error::other(message.into()).into()
}

/// Where a server writes its output. A failure that quotes it says why.
#[derive(Clone)]
struct ServerLog(PathBuf);

impl ServerLog {
    fn read(&self) -> String {
        ["server.out.log", "server.err.log"]
            .iter()
            .map(|name| fs::read_to_string(self.0.join(name)).unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The `message`, followed by what the server wrote while the test ran.
    fn explain(&self, message: impl AsRef<str>) -> TestError {
        test_error(format!("{}\nserver log:\n{}", message.as_ref(), self.read()))
    }
}

fn free_loopback_port() -> TestResult<u16> {
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
    Ok(listener.local_addr()?.port())
}

fn create_dir(path: &Path) -> TestResult {
    fs::create_dir_all(path).map_err(|err| test_error(format!("create {}: {err}", path.display())))
}

/// Generates a key pair of `kind` for `ssh-keygen`, without a passphrase.
fn generate_key(path: &Path, kind: &str) -> TestResult<()> {
    let status =
        Command::new("ssh-keygen").args(["-q", "-t", kind, "-N", "", "-f"]).arg(path).status()?;
    if !status.success() {
        return Err(test_error(format!("ssh-keygen failed to generate a {kind} key")));
    }
    Ok(())
}

/// A key file in the form `known_hosts` records it: its type and its data,
/// without the comment.
fn public_key(path: &Path) -> TestResult<String> {
    let line = fs::read_to_string(path.with_extension("pub"))?;
    let mut fields = line.split_whitespace();
    match (fields.next(), fields.next()) {
        (Some(kind), Some(data)) => Ok(format!("{kind} {data}")),
        _ => Err(test_error(format!("{} is not a public key", path.display()))),
    }
}

/// A key pasted into the quick-connect form.
fn inline_key(key: &str) -> Value {
    json!({ "type": "key_inline", "private_key": key, "passphrase": null })
}

/// A key the server reads from a file, as a saved profile does.
fn file_key(path: &Path) -> Value {
    json!({ "type": "key_file", "key_path": path, "passphrase": null })
}

fn password(secret: &str) -> Value {
    json!({ "type": "password", "password": secret })
}

/// An OpenSSH server on a loopback port, started without root.
struct Sshd {
    child: Child,
    /// The server and every connection it accepts share this process group,
    /// so that stopping the server stops them all.
    process_group: i32,
    port: u16,
    /// What `known_hosts` records for this server, after its address.
    host_key: String,
    /// The account the server logs into: the one running the tests.
    username: String,
    /// Holds the keys and the configuration, which the server reads again for
    /// every connection.
    dir: TempDir,
}

impl Sshd {
    /// Starts a server with a host key of `kind`, or returns `None` when
    /// `sshd` is not installed and there is nothing to test against.
    fn start_with(host_key_kind: &str) -> TestResult<Option<Self>> {
        let Some(program) = find_sshd() else {
            eprintln!("skipping: sshd is not installed");
            return Ok(None);
        };
        let dir = tempfile::Builder::new().prefix("dinotty-sshd-").tempdir()?;
        let file = |name: &str| dir.path().join(name);
        generate_key(&file("host_key"), host_key_kind)?;
        for name in ["accepted_key", "guest_key"] {
            generate_key(&file(name), "ed25519")?;
        }
        // Only `accepted_key` may log in.
        fs::write(
            file("authorized_keys"),
            fs::read_to_string(file("accepted_key").with_extension("pub"))?,
        )?;

        let port = free_loopback_port()?;
        let config = file("sshd_config");
        fs::write(
            &config,
            format!(
                "Port {port}\n\
                 ListenAddress {HOST}\n\
                 HostKey {}\n\
                 AuthorizedKeysFile {}\n\
                 PidFile {}\n\
                 PubkeyAuthentication yes\n\
                 PasswordAuthentication no\n\
                 KbdInteractiveAuthentication no\n\
                 UsePAM no\n\
                 StrictModes no\n\
                 LogLevel VERBOSE\n\
                 Subsystem sftp internal-sftp\n",
                file("host_key").display(),
                file("authorized_keys").display(),
                file("sshd.pid").display(),
            ),
        )?;

        let log = fs::File::create(file("sshd.log"))?;
        let child = Command::new(&program)
            // `-D` stays in the foreground, `-e` logs to stderr, and `-f`
            // keeps the server from reading any other configuration.
            .args(["-D", "-e", "-f"])
            .arg(&config)
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log))
            .spawn()?;
        let mut server = Self {
            process_group: i32::try_from(child.id())?,
            host_key: public_key(&file("host_key"))?,
            username: std::env::var("USER").map_err(|_| test_error("USER is not set"))?,
            port,
            child,
            dir,
        };
        server.wait_until_listening()?;
        Ok(Some(server))
    }

    fn wait_until_listening(&mut self) -> TestResult {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Err(test_error(format!(
                    "sshd exited with {status} before it started listening:\n{}",
                    self.log()
                )));
            }
            if TcpStream::connect_timeout(&address, Duration::from_millis(200)).is_ok() {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(test_error(format!(
                    "sshd did not start listening on port {}:\n{}",
                    self.port,
                    self.log()
                )));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// What the server has logged, for failure messages.
    fn log(&self) -> String {
        fs::read_to_string(self.dir.path().join("sshd.log")).unwrap_or_default()
    }

    /// A quick-connect request for this server. The authentication is the
    /// only thing that differs between the sessions a user can open.
    fn request(&self, auth: &Value) -> Value {
        json!({ "host": HOST, "port": self.port, "username": self.username, "auth": auth })
    }

    /// The private key the server accepts.
    fn accepted_key(&self) -> TestResult<String> {
        Ok(fs::read_to_string(self.dir.path().join("accepted_key"))?)
    }

    /// A private key the server has no record of.
    fn guest_key(&self) -> TestResult<String> {
        Ok(fs::read_to_string(self.dir.path().join("guest_key"))?)
    }

    /// The public half of the guest key.
    fn guest_public_key(&self) -> TestResult<String> {
        public_key(&self.dir.path().join("guest_key"))
    }

    /// Generates a key of `kind` that the server accepts from now on, and
    /// returns its private half. The server reads `authorized_keys` again for
    /// every connection.
    fn add_accepted_key(&self, name: &str, kind: &str) -> TestResult<String> {
        let key = self.dir.path().join(name);
        generate_key(&key, kind)?;
        let mut authorized_keys =
            fs::OpenOptions::new().append(true).open(self.dir.path().join("authorized_keys"))?;
        authorized_keys.write_all(fs::read_to_string(key.with_extension("pub"))?.as_bytes())?;
        Ok(fs::read_to_string(key)?)
    }
}

impl Drop for Sshd {
    fn drop(&mut self) {
        // The signal reaches the connections too. Their shells run in
        // sessions of their own and end when the connections close.
        // SAFETY: `kill` only reads its arguments.
        unsafe {
            libc::kill(-self.process_group, libc::SIGTERM);
        }
        let _ = self.child.wait();
    }
}

/// `sshd` lives in `/usr/sbin` on macOS and on Debian, which is not on `PATH`.
fn find_sshd() -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join("sshd"))
            .find(|candidate| candidate.is_file())
    });
    on_path.or_else(|| {
        ["/usr/sbin", "/usr/local/sbin", "/opt/homebrew/sbin"]
            .iter()
            .map(|dir| Path::new(dir).join("sshd"))
            .find(|candidate| candidate.is_file())
    })
}

/// A `dinotty-server` whose home and configuration directory are temporary.
struct Server {
    child: Child,
    port: u16,
    http: reqwest::Client,
    home: PathBuf,
    config_dir: PathBuf,
    log: ServerLog,
}

impl Server {
    async fn start(tmp: &TempDir) -> TestResult<Self> {
        let port = free_loopback_port()?;
        let home = tmp.path().join("home");
        let xdg_config = tmp.path().join("xdg-config");
        create_dir(&home)?;
        create_dir(&xdg_config)?;

        // Where `settings::config_dir` lands under the environment below.
        #[cfg(target_os = "macos")]
        let config_dir = home.join("Library/Application Support/dinotty");
        #[cfg(not(target_os = "macos"))]
        let config_dir = xdg_config.join("dinotty");

        let child = Command::new(env!("CARGO_BIN_EXE_dinotty-server"))
            .args(["--port", &port.to_string()])
            .current_dir(&home)
            // The server finds its home and its configuration directory
            // through these, which puts its `known_hosts` inside `tmp`.
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("XDG_CONFIG_HOME", &xdg_config)
            .env("DINOTTY_TOKEN", TOKEN)
            .stdin(Stdio::null())
            .stdout(Stdio::from(fs::File::create(tmp.path().join("server.out.log"))?))
            .stderr(Stdio::from(fs::File::create(tmp.path().join("server.err.log"))?))
            .spawn()?;
        let mut server = Self {
            child,
            port,
            http: reqwest::Client::builder().timeout(Duration::from_secs(30)).build()?,
            home,
            config_dir,
            log: ServerLog(tmp.path().to_path_buf()),
        };
        server.wait_until_ready().await?;
        Ok(server)
    }

    async fn wait_until_ready(&mut self) -> TestResult {
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut last_error = String::new();
        while Instant::now() < deadline {
            if let Some(status) = self.child.try_wait()? {
                return Err(self.log.explain(format!("the server exited with {status}")));
            }
            match self
                .http
                .get(format!("http://{HOST}:{}/api/info", self.port))
                .bearer_auth(TOKEN)
                .send()
                .await
            {
                Ok(response) if response.status().is_success() => return Ok(()),
                Ok(response) => last_error = response.status().to_string(),
                Err(err) => last_error = err.to_string(),
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Err(self.log.explain(format!("the server did not start: {last_error}")))
    }

    fn known_hosts(&self) -> PathBuf {
        self.config_dir.join("known_hosts")
    }

    async fn login_cookie(&self) -> TestResult<String> {
        let response = self
            .http
            .post(format!("http://{HOST}:{}/api/auth", self.port))
            .json(&json!({ "token": TOKEN }))
            .send()
            .await?
            .error_for_status()?;
        let set_cookie = response
            .headers()
            .get(reqwest::header::SET_COOKIE)
            .ok_or_else(|| test_error("the login response carries no cookie"))?
            .to_str()?;
        Ok(set_cookie.split(';').next().unwrap_or(set_cookie).to_string())
    }

    /// Opens an SSH session the way the quick-connect form does, and fails the
    /// test with the logs of both servers when the server refuses it.
    async fn open_session(&self, sshd: &Sshd, request: &Value) -> TestResult<Session> {
        match self.try_open_session(request).await? {
            Ok(session) => Ok(session),
            Err((status, reason)) => Err(test_error(format!(
                "the server refused the session with {status}: {reason}\nsshd log:\n{}\nserver log:\n{}",
                sshd.log(),
                self.log.read()
            ))),
        }
    }

    /// Expects the server to refuse the session and returns its reason.
    async fn refused_session(&self, request: &Value) -> TestResult<String> {
        match self.try_open_session(request).await? {
            Ok(session) => {
                Err(test_error(format!("the session opened as pane {}", session.pane_id)))
            }
            Err((status, reason)) => {
                assert_eq!(status, reqwest::StatusCode::INTERNAL_SERVER_ERROR);
                Ok(reason)
            }
        }
    }

    async fn try_open_session(
        &self,
        request: &Value,
    ) -> TestResult<Result<Session, (reqwest::StatusCode, String)>> {
        let response = self
            .http
            .post(format!("http://{HOST}:{}/api/tabs/ssh/quick", self.port))
            .bearer_auth(TOKEN)
            .json(request)
            .send()
            .await?;
        let status = response.status();
        let body: Value = response.json().await?;
        if !status.is_success() {
            let reason = body["error"].as_str().unwrap_or("without a reason").to_string();
            return Ok(Err((status, reason)));
        }
        let field = |name: &str| {
            body[name]
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| test_error(format!("the response has no {name}")))
        };
        Ok(Ok(Session { tab_id: field("tab_id")?, pane_id: field("pane_id")? }))
    }

    /// The tabs the server lists.
    async fn tabs(&self) -> TestResult<Vec<Value>> {
        let tabs: Value = self
            .http
            .get(format!("http://{HOST}:{}/api/tabs", self.port))
            .bearer_auth(TOKEN)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(tabs["tabs"].as_array().cloned().unwrap_or_default())
    }

    async fn wait_until_tab_removed(&self, tab_id: &str) -> TestResult<()> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let listed =
                self.tabs().await?.iter().any(|tab| tab["tab_id"].as_str() == Some(tab_id));
            if !listed {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(test_error(format!(
                    "tab {tab_id} is still listed after its session ended"
                )));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Attaches to a pane as the frontend does and claims a terminal of
    /// `cols` by `rows`.
    async fn attach(&self, pane_id: &str, cols: u16, rows: u16) -> TestResult<Terminal> {
        let cookie = self.login_cookie().await?;
        let mut request =
            format!("ws://{HOST}:{}/ws?paneId={pane_id}", self.port).into_client_request()?;
        request.headers_mut().insert(COOKIE, HeaderValue::from_str(&cookie)?);
        let (ws, _) = tokio_tungstenite::connect_async(request).await?;
        let mut terminal =
            Terminal { ws, output: String::new(), ended: false, log: self.log.clone() };
        // The server sends nothing until the client asks for a snapshot. The
        // claim makes this the client that decides the size of the terminal.
        terminal
            .send(json!({ "type": "snapshot_request", "cols": cols, "rows": rows, "claim": true }))
            .await?;
        Ok(terminal)
    }

    /// Turns a refusal into a failure that quotes the log of the server.
    async fn checked(&self, response: reqwest::Response) -> TestResult<reqwest::Response> {
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let body = response.text().await.unwrap_or_default();
        Err(self.log.explain(format!("the server answered {status} to {body}")))
    }

    /// Writes a file on the host of the SSH session `pane_id`, the way the
    /// editor of an SSH workspace saves one.
    async fn put_remote_file(&self, pane_id: &str, path: &str, content: &str) -> TestResult<()> {
        self.checked(
            self.http
                .put(format!("http://{HOST}:{}/api/workspace/file", self.port))
                .query(&[("pane_id", pane_id), ("path", path)])
                .bearer_auth(TOKEN)
                .json(&json!({ "content": content }))
                .send()
                .await?,
        )
        .await?;
        Ok(())
    }

    async fn read_remote_file(&self, pane_id: &str, path: &str) -> TestResult<String> {
        Ok(self
            .checked(
                self.http
                    .get(format!("http://{HOST}:{}/api/workspace/raw", self.port))
                    .query(&[("pane_id", pane_id), ("path", path)])
                    .bearer_auth(TOKEN)
                    .send()
                    .await?,
            )
            .await?
            .text()
            .await?)
    }

    /// The names of the entries of a directory on the host of the SSH session
    /// `pane_id`.
    async fn list_remote_dir(&self, pane_id: &str, path: &str) -> TestResult<Vec<String>> {
        let list: Value = self
            .checked(
                self.http
                    .get(format!("http://{HOST}:{}/api/workspace/list", self.port))
                    .query(&[("pane_id", pane_id), ("path", path), ("free", "true")])
                    .bearer_auth(TOKEN)
                    .send()
                    .await?,
            )
            .await?
            .json()
            .await?;
        Ok(list["entries"].as_array().map_or_else(Vec::new, |entries| {
            entries.iter().filter_map(|entry| entry["name"].as_str().map(str::to_string)).collect()
        }))
    }

    /// Ends a session the way a user leaving the shell does.
    async fn close_session(&self, session: &Session) -> TestResult<()> {
        let mut terminal = self.attach(&session.pane_id, 80, 24).await?;
        terminal.type_text("exit\r").await?;
        terminal.wait_for_exit().await?;
        self.wait_until_tab_removed(&session.tab_id).await
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The tab and the pane a session was published under.
struct Session {
    tab_id: String,
    pane_id: String,
}

/// What a frontend keeps on a pane: the websocket, and what the pane has sent over it.
struct Terminal {
    ws: WebSocket,
    output: String,
    /// Set once the server reported the end of the session or closed the connection.
    ended: bool,
    /// The log of the server behind the pane, for failure messages.
    log: ServerLog,
}

impl Terminal {
    /// Sends one protocol frame.
    async fn send(&mut self, frame: Value) -> TestResult<()> {
        Ok(self.ws.send(Message::Text(frame.to_string())).await?)
    }

    /// Sends what a user types.
    async fn type_text(&mut self, text: &str) -> TestResult<()> {
        self.send(json!({ "type": "input", "data": text })).await
    }

    fn absorb(&mut self, text: &str) {
        let Ok(message) = serde_json::from_str::<Value>(text) else {
            return;
        };
        match message["type"].as_str() {
            Some("output") => {
                if let Some(data) = message["data"].as_str() {
                    self.output.push_str(data);
                }
            }
            Some("session_exit") => self.ended = true,
            _ => {}
        }
    }

    /// Reads until `stop` shows up in the output or `wait` has passed,
    /// whichever comes first.
    async fn read_for(&mut self, wait: Duration, stop: Option<&str>) -> TestResult<()> {
        let deadline = Instant::now() + wait;
        while !self.ended && stop.is_none_or(|stop| !self.output.contains(stop)) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            match tokio::time::timeout(remaining, self.ws.next()).await {
                Ok(Some(Ok(Message::Text(text)))) => self.absorb(&text),
                Ok(Some(Ok(Message::Close(_))) | None) => self.ended = true,
                Ok(Some(Ok(_))) => {}
                Ok(Some(Err(err))) => return Err(err.into()),
                Err(_) => break,
            }
        }
        Ok(())
    }

    fn expect_output(&self, expected: &str) -> TestResult<()> {
        if self.output.contains(expected) {
            return Ok(());
        }
        Err(self.log.explain(format!(
            "the session {} {expected:?}; it sent:\n{}",
            if self.ended { "ended before it sent" } else { "did not send in time" },
            self.output
        )))
    }

    /// Types `command` until the pane has answered with `expected`, which has
    /// to differ from the echo of the command itself.
    async fn type_until(&mut self, command: &str, expected: &str) -> TestResult<()> {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !self.ended && Instant::now() < deadline {
            self.type_text(&format!("{command}\r")).await?;
            // A shell that is still starting keeps the input waiting, so a
            // command may be typed a second time before either runs.
            self.read_for(Duration::from_millis(750), Some(expected)).await?;
            if self.output.contains(expected) {
                return Ok(());
            }
        }
        self.expect_output(expected)
    }

    /// Waits for the server to report the end of the session.
    async fn wait_for_exit(&mut self) -> TestResult<()> {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !self.ended && Instant::now() < deadline {
            self.read_for(deadline.saturating_duration_since(Instant::now()), None).await?;
        }
        if self.ended {
            return Ok(());
        }
        Err(self.log.explain(format!("the session did not end in time; it sent:\n{}", self.output)))
    }
}

/// An SSH server and a Dinotty server, private to one test.
struct Harness {
    /// Dropped first, so that its sessions end before the SSH server stops.
    server: Server,
    sshd: Sshd,
    /// Outlives both: it holds the home and the configuration of the server.
    _home: TempDir,
}

impl Harness {
    /// `None` when `sshd` is not installed, in which case there is nothing to
    /// test against.
    async fn start() -> TestResult<Option<Self>> {
        Self::start_with_host_key("ed25519").await
    }

    /// [`Harness::start`], with a host key of `kind`.
    async fn start_with_host_key(kind: &str) -> TestResult<Option<Self>> {
        let Some(sshd) = Sshd::start_with(kind)? else {
            return Ok(None);
        };
        let home = tempfile::Builder::new().prefix("dinotty-ssh-smoke-").tempdir()?;
        let server = Server::start(&home).await?;
        Ok(Some(Self { server, sshd, _home: home }))
    }
}

/// What a user does with an SSH tab: type, resize, leave.
#[tokio::test]
async fn ssh_shell_takes_input_and_resizes_and_reports_its_exit() -> TestResult {
    let Some(harness) = Harness::start().await? else {
        return Ok(());
    };
    let server = &harness.server;
    let auth = inline_key(&harness.sshd.accepted_key()?);
    let request = harness.sshd.request(&auth);
    let session = server.open_session(&harness.sshd, &request).await?;

    let mut terminal = server.attach(&session.pane_id, 100, 30).await?;
    terminal.type_until("stty size", "30 100").await?;
    // The quotes keep the answer distinct from the echo of the command.
    terminal.type_until(r#"echo DINOTTY_SMOKE_"OK""#, "DINOTTY_SMOKE_OK").await?;

    terminal.type_text("exit\r").await?;
    terminal.wait_for_exit().await?;
    server.wait_until_tab_removed(&session.tab_id).await
}

/// The server is met for the first time, then recognised, then refused when
/// it presents a different key for the same address.
#[tokio::test]
async fn ssh_server_key_is_recorded_and_a_changed_one_is_refused() -> TestResult {
    let Some(harness) = Harness::start().await? else {
        return Ok(());
    };
    let (server, sshd) = (&harness.server, &harness.sshd);
    let auth = inline_key(&sshd.accepted_key()?);
    let request = sshd.request(&auth);
    let known_hosts = server.known_hosts();
    assert!(!known_hosts.exists(), "a server with a fresh home has no known hosts");

    // An unknown server is trusted the first time, as with
    // `StrictHostKeyChecking=accept-new`, and remembered in the format OpenSSH writes.
    let session = server.open_session(sshd, &request).await?;
    let recorded = format!("[{HOST}]:{} {}\n", sshd.port, sshd.host_key);
    assert_eq!(fs::read_to_string(&known_hosts)?, recorded);
    server.close_session(&session).await?;

    // A server on record is admitted again, and there is nothing new to remember.
    let session = server.open_session(sshd, &request).await?;
    assert_eq!(fs::read_to_string(&known_hosts)?, recorded);
    server.close_session(&session).await?;

    // The same address, another key: what a machine in between would show.
    // This is the entry written above with only the key exchanged, so it is
    // proof that the next connection consults what is on record.
    fs::write(&known_hosts, format!("[{HOST}]:{} {}\n", sshd.port, sshd.guest_public_key()?))?;
    let reason = server.refused_session(&request).await?;
    assert!(reason.contains("Host key mismatch"), "{reason}");
    assert!(server.tabs().await?.is_empty(), "a refused connection leaves no tab");

    // Refusing must not let the new key replace the one on record.
    assert_eq!(
        fs::read_to_string(&known_hosts)?,
        format!("[{HOST}]:{} {}\n", sshd.port, sshd.guest_public_key()?),
        "a refused key replaced the recorded one"
    );
    Ok(())
}

/// A key the server does not know and a wrong password come back as errors
/// promptly, and leave nothing behind.
#[tokio::test]
async fn refused_ssh_credentials_return_an_error_and_leave_no_tab() -> TestResult {
    let Some(harness) = Harness::start().await? else {
        return Ok(());
    };
    let (server, sshd) = (&harness.server, &harness.sshd);

    let auth = inline_key(&sshd.guest_key()?);
    let request = sshd.request(&auth);
    let reason = server.refused_session(&request).await?;
    assert_eq!(reason, "Authentication failed", "for a key the server does not know");

    let request = sshd.request(&password("not the password"));
    let reason = server.refused_session(&request).await?;
    assert_eq!(reason, "Authentication failed", "for a wrong password");

    assert!(server.tabs().await?.is_empty(), "a refused connection leaves no tab");

    // Nothing stuck along the way: the accepted key gets in on the same server.
    let auth = inline_key(&sshd.accepted_key()?);
    let request = sshd.request(&auth);
    let session = server.open_session(sshd, &request).await?;
    server.close_session(&session).await
}

/// The file browser of an SSH workspace: SFTP on a second channel of the
/// connection, in both directions.
#[tokio::test]
async fn remote_files_are_listed_read_and_written_over_sftp() -> TestResult {
    let Some(harness) = Harness::start().await? else {
        return Ok(());
    };
    let (server, sshd) = (&harness.server, &harness.sshd);
    let request = sshd.request(&inline_key(&sshd.accepted_key()?));
    let session = server.open_session(sshd, &request).await?;

    // A directory on the host of the server. The file is larger than a
    // packet, so that the transfer depends on the flow control of the channel.
    let dir = server.home.join("remote files");
    create_dir(&dir)?;
    let path = |name: &str| dir.join(name).display().to_string();
    let content = "a line of a file that travels over SFTP\n".repeat(5000);

    server.put_remote_file(&session.pane_id, &path("notes.txt"), &content).await?;
    assert_eq!(fs::read_to_string(dir.join("notes.txt"))?, content, "of what was written");
    let read = server.read_remote_file(&session.pane_id, &path("notes.txt")).await?;
    assert_eq!(read, content, "of what was read back");
    assert_eq!(server.list_remote_dir(&session.pane_id, &path("")).await?, ["notes.txt"]);

    server.close_session(&session).await
}

/// Users keep keys of more than one kind, and each has to get them in.
#[tokio::test]
async fn keys_of_each_type_log_in() -> TestResult {
    let Some(harness) = Harness::start().await? else {
        return Ok(());
    };
    let (server, sshd) = (&harness.server, &harness.sshd);
    for kind in ["ed25519", "rsa", "ecdsa"] {
        let key = sshd.add_accepted_key(&format!("accepted_{kind}"), kind)?;
        let request = sshd.request(&inline_key(&key));
        let session = server.open_session(sshd, &request).await;
        let session = session.map_err(|err| test_error(format!("a {kind} key: {err}")))?;
        server.close_session(&session).await?;
    }
    Ok(())
}

/// Whatever kind of key a server has, it is recorded under the name OpenSSH
/// gives that kind.
#[tokio::test]
async fn each_host_key_type_is_recorded_under_its_name() -> TestResult {
    for kind in ["ed25519", "rsa", "ecdsa"] {
        let Some(harness) = Harness::start_with_host_key(kind).await? else {
            return Ok(());
        };
        let (server, sshd) = (&harness.server, &harness.sshd);
        let request = sshd.request(&inline_key(&sshd.accepted_key()?));
        let session = server.open_session(sshd, &request).await?;

        let recorded = fs::read_to_string(server.known_hosts())?;
        assert_eq!(
            recorded,
            format!("[{HOST}]:{} {}\n", sshd.port, sshd.host_key),
            "for a {kind} host key"
        );
        server.close_session(&session).await?;
    }
    Ok(())
}

/// A key the server reads from a file, and a shell that starts in the
/// directory the user asked for.
#[tokio::test]
async fn ssh_key_file_opens_the_shell_in_the_requested_directory() -> TestResult {
    let Some(harness) = Harness::start().await? else {
        return Ok(());
    };
    let (server, sshd) = (&harness.server, &harness.sshd);

    // A key file has to live under the home of the server's own user, which
    // is the temporary home the server was started with. `fs::copy` keeps the
    // private mode `ssh-keygen` gave the key.
    let ssh_dir = server.home.join(".ssh");
    create_dir(&ssh_dir)?;
    let key_path = ssh_dir.join("id_smoke");
    fs::copy(sshd.dir.path().join("accepted_key"), &key_path)?;

    // The name exercises the quoting of the `cd` the server sends.
    let remote_dir = server.home.join("remote dir's");
    create_dir(&remote_dir)?;

    let mut request = sshd.request(&file_key(&key_path));
    request["initial_cwd"] = json!(remote_dir);
    let session = server.open_session(sshd, &request).await?;

    let mut terminal = server.attach(&session.pane_id, 80, 24).await?;
    terminal.type_until("pwd", "remote dir's\r\n").await?;

    // The tab reports where its shell is, for the file browser.
    let tabs = server.tabs().await?;
    let cwd = tabs
        .iter()
        .find(|tab| tab["tab_id"].as_str() == Some(session.tab_id.as_str()))
        .and_then(|tab| tab["cwd"].as_str())
        .ok_or_else(|| test_error(format!("tab {} reports no cwd", session.tab_id)))?;
    assert_eq!(PathBuf::from(cwd), remote_dir);

    terminal.type_text("exit\r").await?;
    terminal.wait_for_exit().await?;
    server.wait_until_tab_removed(&session.tab_id).await
}
