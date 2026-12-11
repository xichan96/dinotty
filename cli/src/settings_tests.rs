use super::*;

#[test]
fn settings_value_walks_dot_paths_and_arrays() {
    let settings = serde_json::json!({
        "notification": {
            "enabled": true,
            "keyword_match": [{ "pattern": "error" }]
        }
    });
    assert_eq!(settings_value(&settings, ""), Some(&settings));
    assert_eq!(
        settings_value(&settings, "notification.enabled").and_then(serde_json::Value::as_bool),
        Some(true)
    );
    assert_eq!(
        settings_value(&settings, "notification.keyword_match.0.pattern")
            .and_then(serde_json::Value::as_str),
        Some("error")
    );
    assert!(settings_value(&settings, "notification.missing").is_none());
    assert!(settings_value(&settings, "notification.keyword_match.nope").is_none());
}

#[test]
fn settings_set_value_updates_nested_values_and_reports_missing_paths() {
    let mut settings = serde_json::json!({
        "notification": { "enabled": true },
        "locale": "en",
        "hooks": [{ "enabled": true }]
    });
    settings_set_value(&mut settings, "notification.enabled", serde_json::json!(false)).unwrap();
    settings_set_value(&mut settings, "locale", serde_json::json!("de")).unwrap();
    settings_set_value(&mut settings, "hooks.0.enabled", serde_json::json!(false)).unwrap();
    assert_eq!(settings["notification"]["enabled"], serde_json::json!(false));
    assert_eq!(settings["locale"], serde_json::json!("de"));
    assert_eq!(settings["hooks"][0]["enabled"], serde_json::json!(false));

    let error = settings_set_value(&mut settings, "notification.missing", serde_json::json!(1))
        .unwrap_err();
    assert_eq!(error.code, "PATH_NOT_FOUND");
    assert!(settings_set_value(&mut settings, "hooks.1.enabled", serde_json::json!(true)).is_err());
}

#[test]
fn settings_merge_patch_merges_objects_and_deletes_nulls() {
    let mut settings = serde_json::json!({
        "a": 1,
        "notification": { "enabled": true, "idle_reminder": false },
        "hooks": [1, 2]
    });
    let patch = serde_json::json!({
        "notification": { "idle_reminder": true },
        "hooks": [3],
        "gone": null
    });
    merge_settings_patch(&mut settings, &patch);
    assert_eq!(
        settings,
        serde_json::json!({
            "a": 1,
            "notification": { "enabled": true, "idle_reminder": true },
            "hooks": [3]
        })
    );
}

#[test]
fn settings_prepare_put_marks_the_client_schema_version() {
    let mut settings = serde_json::json!({ "settings_version": 14 });
    prepare_settings_put(&mut settings);
    assert_eq!(settings["client_settings_version"], serde_json::json!(14));
}

#[test]
fn redact_settings_secrets_hides_ssh_and_tokens() {
    let mut settings = serde_json::json!({
        "ssh_profiles": [{
            "auth": { "type": "password", "password": "secret", "passphrase": "phrase" }
        }],
        "remote_servers": [{ "token": "server-secret", "has_token": true }],
        "nested": { "private_key": "key", "name": "keep" }
    });
    redact_settings_secrets(&mut settings);
    assert_eq!(settings["ssh_profiles"][0]["auth"]["password"], "<redacted>");
    assert_eq!(settings["ssh_profiles"][0]["auth"]["passphrase"], "<redacted>");
    assert_eq!(settings["remote_servers"][0]["token"], "<redacted>");
    assert_eq!(settings["nested"]["private_key"], "<redacted>");
    assert_eq!(settings["nested"]["name"], "keep");
}

#[test]
fn notify_payload_and_summary_are_stable() {
    let payload = notify_payload("Build done", Some("CI"), "success", Some("p1"));
    assert_eq!(
        payload,
        serde_json::json!({
            "body": "Build done",
            "title": "CI",
            "notification_type": "success",
            "pane_id": "p1"
        })
    );
    assert_eq!(
        notify_payload("hi", None, "info", None),
        serde_json::json!({ "body": "hi", "notification_type": "info" })
    );
    assert_eq!(notify_summary(&serde_json::json!({ "notif_id": "n1" })), "Notification sent.");
    assert_eq!(
        notify_summary(&serde_json::json!({ "status": "suppressed", "reason": "quiet_hours" })),
        "Notification suppressed: quiet_hours"
    );
}
