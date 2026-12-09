//! The token management API: the hash that authenticates a token stays in
//! `tokens.json` and never reaches an HTTP response or the server log.

mod support;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use support::{test_error, Server, TestResult, TOKEN};

/// Mints a token with `capabilities` and returns the response body, which
/// carries the raw token once together with its metadata.
async fn create_token(server: &Server, capabilities: &[&str]) -> TestResult<Value> {
    let response = server
        .http
        .post(server.url("/api/tokens"))
        .bearer_auth(TOKEN)
        .json(&json!({
            "name": "api-test",
            "description": "token api test",
            "capabilities": capabilities,
        }))
        .send()
        .await?;
    let status = response.status();
    let body: Value = response.json().await?;
    assert_eq!(status, reqwest::StatusCode::CREATED, "create token: {body}");
    Ok(body)
}

fn field<'a>(value: &'a Value, name: &str) -> TestResult<&'a str> {
    value[name].as_str().ok_or_else(|| test_error(format!("missing `{name}` in {value}")))
}

fn sha256_hex(raw: &str) -> String {
    use std::fmt::Write;
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// GET, PUT and POST bodies never mention the hash — not as a field, not as
/// the value stored on disk.
#[tokio::test]
async fn token_responses_omit_the_hash() -> TestResult {
    let home = tempfile::Builder::new().prefix("dinotty-token-api-").tempdir()?;
    let server = Server::start(&home, None).await?;

    let created = create_token(&server, &["settings:read"]).await?;
    let raw = field(&created, "token")?;
    let hash = sha256_hex(raw);

    let info = &created["token_info"];
    assert!(info.get("token_hash").is_none(), "create response carried the hash: {info}");
    assert!(!info.to_string().contains(&hash), "create response leaked the hash: {info}");
    let id = field(info, "id")?.to_string();
    assert_ne!(field(info, "token_prefix")?, "", "the prefix should not be empty");

    let list = server
        .checked(server.http.get(server.url("/api/tokens")).bearer_auth(TOKEN).send().await?)
        .await?
        .text()
        .await?;
    assert!(!list.contains("token_hash"), "list response carried the hash: {list}");
    assert!(!list.contains(&hash), "list response leaked the hash: {list}");
    let listed: Value = serde_json::from_str(&list)?;
    let entry = listed["tokens"]
        .as_array()
        .and_then(|tokens| tokens.iter().find(|token| token["id"] == id.as_str()))
        .ok_or_else(|| test_error(format!("the created token is not listed: {listed}")))?;
    assert!(entry.get("token_hash").is_none(), "listed entry carried the hash: {entry}");

    let detail = server
        .checked(
            server
                .http
                .get(server.url(&format!("/api/tokens/{id}")))
                .bearer_auth(TOKEN)
                .send()
                .await?,
        )
        .await?
        .text()
        .await?;
    assert!(!detail.contains("token_hash"), "detail response carried the hash: {detail}");
    assert!(!detail.contains(&hash), "detail response leaked the hash: {detail}");

    let updated = server
        .checked(
            server
                .http
                .put(server.url(&format!("/api/tokens/{id}")))
                .bearer_auth(TOKEN)
                .json(&json!({ "name": "renamed" }))
                .send()
                .await?,
        )
        .await?
        .text()
        .await?;
    assert!(!updated.contains("token_hash"), "update response carried the hash: {updated}");
    assert!(!updated.contains(&hash), "update response leaked the hash: {updated}");
    let updated: Value = serde_json::from_str(&updated)?;
    assert_eq!(updated["name"], "renamed");

    assert!(!server.log.read().contains(&hash), "the server log leaked the hash");

    Ok(())
}

/// `tokens.json` keeps the hash, authentication compares against it, and
/// revoking removes the record so the raw token stops working.
#[tokio::test]
async fn tokens_json_keeps_the_hash_and_authentication_uses_it() -> TestResult {
    let home = tempfile::Builder::new().prefix("dinotty-token-api-").tempdir()?;
    let server = Server::start(&home, None).await?;

    let created = create_token(&server, &["settings:read"]).await?;
    let raw = field(&created, "token")?.to_string();
    let id = field(&created["token_info"], "id")?.to_string();
    let hash = sha256_hex(&raw);

    // The minted token authenticates, so the hash stored for it matches.
    let status =
        server.http.get(server.url("/api/tokens")).bearer_auth(&raw).send().await?.status();
    assert_eq!(status, reqwest::StatusCode::OK, "the minted token should authenticate");

    let records = read_tokens_json(&server)?;
    let record = records
        .iter()
        .find(|record| record["id"] == id.as_str())
        .ok_or_else(|| test_error(format!("token {id} missing from tokens.json: {records:?}")))?;
    assert_eq!(field(record, "token_hash")?, hash, "tokens.json should keep the hash");

    // Revoking removes the record and the raw token stops authenticating.
    let status = server
        .http
        .delete(server.url(&format!("/api/tokens/{id}")))
        .bearer_auth(TOKEN)
        .send()
        .await?
        .status();
    assert_eq!(status, reqwest::StatusCode::OK);

    let status =
        server.http.get(server.url("/api/tokens")).bearer_auth(&raw).send().await?.status();
    assert_eq!(status, reqwest::StatusCode::UNAUTHORIZED, "a revoked token must not authenticate");

    let records = read_tokens_json(&server)?;
    assert!(
        !records.iter().any(|record| record["id"] == id.as_str()),
        "the revoked token should be gone from tokens.json: {records:?}"
    );

    Ok(())
}

fn read_tokens_json(server: &Server) -> TestResult<Vec<Value>> {
    let path = server.tokens_path();
    let data = std::fs::read_to_string(&path)
        .map_err(|err| test_error(format!("read {}: {err}", path.display())))?;
    Ok(serde_json::from_str(&data)?)
}
