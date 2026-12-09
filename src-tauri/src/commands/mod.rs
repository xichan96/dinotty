//! Tauri command layer, grouped by responsibility.
//!
//! `main.rs` keeps process bootstrap (launch intent, port parsing, Tauri
//! builder wiring); the invoke handlers live here.

pub(crate) mod fs;
pub(crate) mod net;
pub(crate) mod pty;
pub(crate) mod window;

use std::sync::OnceLock;

static EMBEDDED_HTTP_PORT: OnceLock<u16> = OnceLock::new();

/// Records the port the embedded server bound, for command handlers that build
/// loopback URLs before the server task has been polled.
pub(crate) fn set_embedded_http_port(port: u16) {
    let _ = EMBEDDED_HTTP_PORT.set(port);
}

/// Returns the bound embedded-server port, falling back to the configured
/// default when the server has not started.
pub(crate) fn embedded_http_port() -> u16 {
    EMBEDDED_HTTP_PORT.get().copied().unwrap_or_else(crate::default_port)
}
