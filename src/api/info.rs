//! `GET /api/info` - what a client (or a hub probing this server) can learn
//! about it without authenticating to anything else.
//!
//! The payload lives here rather than in either handler because the two hosts
//! (`src/main.rs` and the Tauri embedded server) mount separate routers over
//! separate `AppState` types, but they have to answer identically. One shared
//! function is what stops the answers from drifting - which is how
//! `settings_version` came to be missing from both while the remote-server
//! probe that consumes it already expected it.

use serde::Serialize;

use crate::settings::CURRENT_SETTINGS_VERSION;

/// Body of `GET /api/info`.
///
/// Both hosts answer with this type, and hubs probe it across versions. Fields
/// added after a release (`settings_version`, `capabilities`) are absent from
/// older servers' answers, so a consumer must treat them as optional; this
/// type describes what *this* binary sends.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Debug, Serialize)]
pub struct InfoResponse {
    pub lan_ip: String,
    pub port: u16,
    pub version: String,
    pub repo_url: String,
    pub settings_version: u32,
    pub capabilities: Vec<String>,
}

/// Build the `/api/info` payload.
///
/// `lan_ip` is the address to hand to another device on the same network;
/// `port` and `version` belong to the process answering.
///
/// `settings_version` is [`CURRENT_SETTINGS_VERSION`] - the schema version the
/// *binary* speaks - and deliberately not the stored `Settings::settings_version`.
/// A hub probes this endpoint to decide whether it can talk to the upstream, so
/// the answer has to describe what the upstream accepts, not how old its config
/// file happens to be (an upgraded binary can be sitting on a config it has not
/// migrated yet, and `load_settings` migrates it forward anyway).
///
/// The field is additive: consumers older than it ignore it, and a consumer
/// that needs it treats its absence as "this upstream is too old to say" rather
/// than as an error.
#[must_use]
pub fn info_payload(port: u16, version: &str, repo_url: &str) -> InfoResponse {
    let lan_ip =
        local_ip_address::local_ip().map_or_else(|_| "127.0.0.1".to_string(), |ip| ip.to_string());
    InfoResponse {
        lan_ip,
        port,
        version: version.to_owned(),
        repo_url: repo_url.to_owned(),
        settings_version: CURRENT_SETTINGS_VERSION,
        capabilities: CAPABILITIES.iter().map(|capability| (*capability).to_owned()).collect(),
    }
}

/// What this build can be asked to do, beyond what the wire protocol has always
/// meant.
///
/// A hub relays to servers it did not build and cannot upgrade, so a *client*
/// that is newer than the server it is addressed to has to know which of its
/// calls that server will understand - and the relay is a pass-through, so
/// nothing between the two can absorb the difference. The version string cannot
/// answer this: it is bumped per release, not per feature, so a build carrying
/// a new op and one that predates it routinely report the same `version`. Only
/// the server itself knows, and this is where it says so.
///
/// A capability is named for the *call* it unlocks, in the vocabulary of the
/// code that has to branch on it. Renaming one silently downgrades every
/// client, so treat these strings as wire format.
///
/// Absence is the answer for anything older: a server that predates this field
/// returns no `capabilities` key at all, and a consumer must read that as "no"
/// rather than as "cannot tell".
pub const CAPABILITIES: &[&str] = &[
    // `McOp::Set` is understood. It is the only way to drive Mission Control's
    // open bit to a chosen state; a server without it knows only `Toggle`,
    // which is not idempotent and closes the overview for *every* client
    // attached to it.
    "mc_op_set",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The remote-server probe reads exactly these keys out of this payload, so
    /// a rename (or a moved/added key) would silently break an existing
    /// consumer. The string comparison also pins the field order the old
    /// hand-built object had.
    #[test]
    fn response_keeps_the_legacy_wire_shape() {
        let response = InfoResponse {
            lan_ip: "192.168.1.10".to_string(),
            port: 58911,
            version: "0.26.0".to_string(),
            repo_url: "https://example.invalid/repo".to_string(),
            settings_version: CURRENT_SETTINGS_VERSION,
            capabilities: CAPABILITIES.iter().map(|capability| (*capability).to_owned()).collect(),
        };

        let expected = format!(
            concat!(
                r#"{{"lan_ip":"192.168.1.10","port":58911,"version":"0.26.0","#,
                r#""repo_url":"https://example.invalid/repo","#,
                r#""settings_version":{},"#,
                r#""capabilities":["mc_op_set"]}}"#,
            ),
            CURRENT_SETTINGS_VERSION
        );
        assert_eq!(serde_json::to_string(&response).unwrap(), expected);
    }

    #[test]
    fn payload_reports_the_binary_settings_version_the_probe_reads() {
        let payload = info_payload(58911, "0.26.0", "https://example.invalid/repo");

        assert_eq!(payload.settings_version, CURRENT_SETTINGS_VERSION);
        assert_eq!(payload.capabilities, vec!["mc_op_set".to_string()]);
        // The pre-existing fields must not be disturbed by the addition.
        assert_eq!(payload.port, 58911);
        assert_eq!(payload.version, "0.26.0");
        assert_eq!(payload.repo_url, "https://example.invalid/repo");
        assert!(!payload.lan_ip.is_empty(), "lan_ip must still be reported");
    }
}
