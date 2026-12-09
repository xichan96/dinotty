//! A `dinotty-server` of its own for an integration test, and a client that
//! talks to one of its terminals the way the frontend does.
//!
//! The server runs with its home inside a temporary directory, so that nothing
//! it keeps lands in the real one, and it listens on a free loopback port with
//! a token of the test's own. It never touches an instance that is running.
//!
//! Every test binary that includes this module uses a different part of it.
#![allow(dead_code, reason = "each test binary that includes this module uses another part of it")]

use std::fs;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{header::COOKIE, HeaderValue};
use tokio_tungstenite::tungstenite::Message;

pub type TestError = Box<dyn std::error::Error + Send + Sync>;
pub type TestResult<T = ()> = Result<T, TestError>;

/// The address the server listens on.
pub const HOST: &str = "127.0.0.1";
/// The token the server is started with.
pub const TOKEN: &str = "integration-test-token";

pub type WebSocket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

pub fn test_error(message: impl Into<String>) -> TestError {
    io::Error::other(message.into()).into()
}

/// Where a server writes its output. A failure that quotes it says why.
#[derive(Clone)]
pub struct ServerLog(PathBuf);

impl ServerLog {
    /// What the server has written so far.
    pub fn read(&self) -> String {
        ["server.out.log", "server.err.log"]
            .iter()
            .map(|name| fs::read_to_string(self.0.join(name)).unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The `message`, followed by what the server wrote while the test ran.
    pub fn explain(&self, message: impl AsRef<str>) -> TestError {
        test_error(format!("{}\nserver log:\n{}", message.as_ref(), self.read()))
    }
}

pub fn free_loopback_port() -> TestResult<u16> {
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
    Ok(listener.local_addr()?.port())
}

pub fn create_dir(path: &Path) -> TestResult {
    fs::create_dir_all(path).map_err(|err| test_error(format!("create {}: {err}", path.display())))
}

/// A `dinotty-server` whose home and configuration directory are temporary.
pub struct Server {
    child: Child,
    pub port: u16,
    pub http: reqwest::Client,
    pub home: PathBuf,
    config_dir: PathBuf,
    /// What the server has written, for failure messages.
    pub log: ServerLog,
}

impl Server {
    /// Starts a server with its home inside `home`. `shell` is the program its
    /// terminals run, for a test that needs to know what the terminal is
    /// talking to; it is the user's shell otherwise.
    pub async fn start(home: &TempDir, shell: Option<&Path>) -> TestResult<Self> {
        Self::start_with_env(home, shell, &[]).await
    }

    /// Starts a server as [`Server::start`] does, with `extra_env` added to
    /// its environment; a variable that is already set is replaced.
    pub async fn start_with_env(
        home: &TempDir,
        shell: Option<&Path>,
        extra_env: &[(&str, &str)],
    ) -> TestResult<Self> {
        let port = free_loopback_port()?;
        let user_home = home.path().join("home");
        let xdg_config = home.path().join("xdg-config");
        let config_dir = home.path().join("config");
        create_dir(&user_home)?;
        create_dir(&xdg_config)?;
        create_dir(&config_dir)?;

        let mut command = Command::new(env!("CARGO_BIN_EXE_dinotty-server"));
        command
            .args(["--port", &port.to_string()])
            .current_dir(&user_home)
            // The server finds its home through these and its configuration
            // directory through the explicit override: the platform location
            // (`dirs::config_dir`) cannot be redirected by the other variables
            // on Windows, where it resolves the roaming AppData folder.
            .env("HOME", &user_home)
            .env("USERPROFILE", &user_home)
            .env("XDG_CONFIG_HOME", &xdg_config)
            .env("DINOTTY_CONFIG_DIR", &config_dir)
            .env("DINOTTY_TOKEN", TOKEN)
            .stdin(Stdio::null())
            .stdout(Stdio::from(fs::File::create(home.path().join("server.out.log"))?))
            .stderr(Stdio::from(fs::File::create(home.path().join("server.err.log"))?));
        if let Some(shell) = shell {
            command.env("DINOTTY_SHELL", shell);
        }
        for (key, value) in extra_env {
            command.env(key, value);
        }
        let child = command.spawn()?;
        let mut server = Self {
            child,
            port,
            http: reqwest::Client::builder().timeout(Duration::from_secs(30)).build()?,
            home: user_home,
            config_dir,
            log: ServerLog(home.path().to_path_buf()),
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
            match self.http.get(self.url("/api/info")).bearer_auth(TOKEN).send().await {
                Ok(response) if response.status().is_success() => return Ok(()),
                Ok(response) => last_error = response.status().to_string(),
                Err(err) => last_error = err.to_string(),
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Err(self.log.explain(format!("the server did not start: {last_error}")))
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{HOST}:{port}{path}", port = self.port)
    }

    /// The `known_hosts` of the server.
    pub fn known_hosts(&self) -> PathBuf {
        self.config_dir.join("known_hosts")
    }

    /// The `tokens.json` of the server: the on-disk token records.
    pub fn tokens_path(&self) -> PathBuf {
        self.config_dir.join("tokens.json")
    }

    pub async fn login_cookie(&self) -> TestResult<String> {
        let response = self
            .http
            .post(self.url("/api/auth"))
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

    /// Turns a refusal into a failure that quotes the log of the server.
    pub async fn checked(&self, response: reqwest::Response) -> TestResult<reqwest::Response> {
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let body = response.text().await.unwrap_or_default();
        Err(self.log.explain(format!("the server answered {status} to {body}")))
    }

    /// The tabs the server lists.
    pub async fn tabs(&self) -> TestResult<Vec<Value>> {
        let tabs: Value = self
            .checked(self.http.get(self.url("/api/tabs")).bearer_auth(TOKEN).send().await?)
            .await?
            .json()
            .await?;
        Ok(tabs["tabs"].as_array().cloned().unwrap_or_default())
    }

    pub async fn wait_until_tab_removed(&self, tab_id: &str) -> TestResult<()> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let listed = self.tabs().await?.iter().any(|tab| tab["tab_id"] == tab_id);
            if !listed {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(self
                    .log
                    .explain(format!("tab {tab_id} is still listed after its session ended")));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Opens a terminal in `cwd`, the way the new-tab button does.
    pub async fn create_tab(&self, cwd: &Path) -> TestResult<Session> {
        let response = self
            .checked(
                self.http
                    .post(self.url("/api/tabs"))
                    .bearer_auth(TOKEN)
                    .json(&json!({ "cwd": cwd }))
                    .send()
                    .await?,
            )
            .await?;
        Session::from_response(&response.json().await?)
    }

    /// Connects to the terminal websocket of `pane_id`. The server sends
    /// nothing until the client asks for a snapshot.
    pub async fn connect(&self, pane_id: &str) -> TestResult<Terminal> {
        let cookie = self.login_cookie().await?;
        let mut request =
            format!("ws://{HOST}:{}/ws?paneId={pane_id}", self.port).into_client_request()?;
        request.headers_mut().insert(COOKIE, HeaderValue::from_str(&cookie)?);
        let (ws, _) = tokio_tungstenite::connect_async(request).await?;
        Ok(Terminal {
            ws,
            output: String::new(),
            ended: false,
            messages: Vec::new(),
            log: self.log.clone(),
        })
    }

    /// The status with which the server answers a websocket upgrade for
    /// `path_and_query`, for a request it is expected to refuse.
    pub async fn refused_websocket(&self, path_and_query: &str) -> TestResult<reqwest::StatusCode> {
        let cookie = self.login_cookie().await?;
        let mut request = format!("ws://{HOST}:{port}{path_and_query}", port = self.port)
            .into_client_request()?;
        request.headers_mut().insert(COOKIE, HeaderValue::from_str(&cookie)?);
        match tokio_tungstenite::connect_async(request).await {
            Ok(_) => Ok(reqwest::StatusCode::OK),
            Err(tokio_tungstenite::tungstenite::Error::Http(response)) => {
                Ok(reqwest::StatusCode::from_u16(response.status().as_u16())?)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Attaches to a pane as the frontend does, claiming a terminal of `cols`
    /// by `rows`.
    pub async fn attach(&self, pane_id: &str, cols: u16, rows: u16) -> TestResult<Terminal> {
        let mut terminal = self.connect(pane_id).await?;
        terminal.claim_snapshot(cols, rows).await?;
        Ok(terminal)
    }

    /// Ends a session the way a user leaving the shell does.
    pub async fn close_session(&self, session: &Session) -> TestResult<()> {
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
pub struct Session {
    pub tab_id: String,
    pub pane_id: String,
}

impl Session {
    /// The session out of the response of the route that created it.
    pub fn from_response(body: &Value) -> TestResult<Self> {
        let field = |name: &str| {
            body[name]
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| test_error(format!("the response has no {name}")))
        };
        Ok(Self { tab_id: field("tab_id")?, pane_id: field("pane_id")? })
    }
}

/// What a frontend keeps on a terminal: the websocket, and what the terminal
/// has sent over it.
pub struct Terminal {
    ws: WebSocket,
    /// The output so far, as the terminal sent it.
    pub output: String,
    /// Set once the server reported the end of the session or closed the connection.
    pub ended: bool,
    /// Every message other than output that arrived, oldest first.
    messages: Vec<Value>,
    /// The log of the server behind the terminal, for failure messages.
    log: ServerLog,
}

impl Terminal {
    /// Sends one protocol frame.
    pub async fn send(&mut self, frame: Value) -> TestResult<()> {
        Ok(self.ws.send(Message::Text(frame.to_string().into())).await?)
    }

    /// Sends what a user types.
    pub async fn type_text(&mut self, text: &str) -> TestResult<()> {
        self.send(json!({ "type": "input", "data": text })).await
    }

    /// Asks for the screen as it is, in a terminal of `cols` by `rows`, and
    /// takes the say over the size of the terminal.
    pub async fn claim_snapshot(&mut self, cols: u16, rows: u16) -> TestResult<()> {
        self.send(json!({ "type": "snapshot_request", "cols": cols, "rows": rows, "claim": true }))
            .await
    }

    /// Asks for a terminal of `cols` by `rows`, leaving the say over the size
    /// where it is.
    pub async fn resize(&mut self, cols: u16, rows: u16) -> TestResult<()> {
        self.send(json!({ "type": "resize", "cols": cols, "rows": rows })).await
    }

    /// Takes the say over the size of the terminal and sets it to `cols` by
    /// `rows`.
    pub async fn claim(&mut self, cols: u16, rows: u16) -> TestResult<()> {
        self.send(json!({ "type": "claim", "cols": cols, "rows": rows })).await
    }

    /// Types `text`, taking the say over the size of the terminal first.
    pub async fn type_claiming(&mut self, text: &str, cols: u16, rows: u16) -> TestResult<()> {
        self.send(json!({
            "type": "input",
            "data": text,
            "claim": { "cols": cols, "rows": rows },
        }))
        .await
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
            Some("session_exit") => {
                self.messages.push(message);
                self.ended = true;
            }
            _ => self.messages.push(message),
        }
    }

    /// What the terminal sent, for a failure message.
    fn received(&self) -> String {
        let kinds: Vec<&str> =
            self.messages.iter().filter_map(|message| message["type"].as_str()).collect();
        format!("output:\n{}\nother messages: {kinds:?}", self.output)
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

    /// Waits for a message of `kind` other than output, such as `reconnected`
    /// or `replay_end`, and returns it.
    pub async fn wait_for_message(&mut self, kind: &str) -> TestResult<Value> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(message) = self.messages.iter().find(|message| message["type"] == kind) {
                return Ok(message.clone());
            }
            if self.ended || Instant::now() >= deadline {
                return Err(self.log.explain(format!(
                    "the session {} a {kind:?} message; it sent:\n{}",
                    if self.ended { "ended before it sent" } else { "did not send in time" },
                    self.received()
                )));
            }
            self.read_for(Duration::from_millis(100), None).await?;
        }
    }

    fn expect_output(&self, expected: &str) -> TestResult<()> {
        if self.output.contains(expected) {
            return Ok(());
        }
        Err(self.log.explain(format!(
            "the session {} {expected:?}; it sent:\n{}",
            if self.ended { "ended before it sent" } else { "did not send in time" },
            self.received()
        )))
    }

    /// Waits until the terminal has sent `expected`.
    pub async fn wait_until(&mut self, expected: &str) -> TestResult<()> {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !self.ended && Instant::now() < deadline && !self.output.contains(expected) {
            self.read_for(deadline.saturating_duration_since(Instant::now()), Some(expected))
                .await?;
        }
        self.expect_output(expected)
    }

    /// Types `command` until the terminal has answered with `expected`, which
    /// has to differ from the echo of the command itself.
    pub async fn type_until(&mut self, command: &str, expected: &str) -> TestResult<()> {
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
    pub async fn wait_for_exit(&mut self) -> TestResult<()> {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !self.ended && Instant::now() < deadline {
            self.read_for(deadline.saturating_duration_since(Instant::now()), None).await?;
        }
        if self.ended {
            return Ok(());
        }
        Err(self
            .log
            .explain(format!("the session did not end in time; it sent:\n{}", self.received())))
    }
}
