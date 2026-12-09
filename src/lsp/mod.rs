//! Frontend-owned LSP client bridge.
//!
//! The browser runs Monaco 0.55's built-in `monaco.lsp.MonacoLspClient` and
//! speaks JSON-RPC over a WebSocket. This module owns the language-server
//! process, translates between WebSocket JSON messages and stdio
//! `Content-Length` frames, and keeps the server confined to the pane root.

mod protocol;
mod registry;
mod router;
mod uri;
mod ws;

pub use router::router;
pub(crate) use uri::path_to_file_uri;
pub use ws::{lsp_handler, lsp_resolve};

#[cfg(test)]
mod tests;
