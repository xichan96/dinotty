//! Response bodies for the auth routes.

use serde::Serialize;

use super::session::SessionInfo;

/// Response of the login routes (and logout): a session cookie was set.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct AuthOkResponse {
    pub ok: bool,
}

/// Response of `POST /api/auth/request-code`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct RequestCodeResponse {
    pub request_id: String,
}

/// Response of `GET /api/auth/sessions`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct SessionsResponse {
    pub sessions: Vec<SessionInfo>,
}

/// Response of `GET /api/token`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct TokenValueResponse {
    pub token: String,
}

/// Response of `GET /api/token-configured`: what the login page needs before a
/// session exists.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct TokenConfiguredResponse {
    pub configured: bool,
    pub server_mode: bool,
    pub local_access: bool,
    pub login_method: String,
}
