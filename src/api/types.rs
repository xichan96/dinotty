//! Small response bodies shared by several route modules.

use serde::Serialize;

/// The answer to a command that has nothing else to say.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct OkResponse {
    pub ok: bool,
}
