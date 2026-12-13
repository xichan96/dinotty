use super::*;
use serde_json::json;

/// A 16-colour palette, distinct per slot so a shifted entry is visible.
fn palette() -> Value {
    Value::Array(
        (0..16)
            .map(|i| Value::String(format!("#{:02x}{:02x}{:02x}", i * 17, i * 17, i * 17)))
            .collect(),
    )
}

/// A complete, valid theme document.
///
/// `nested` puts the colours under `colors` (the `SavedTheme` shape, i.e.
/// what this app's own export looks like) instead of at the root. `extra`
/// is merged over the top, which is how the individual tests break exactly
/// one thing at a time.
fn theme(nested: bool, extra: Value) -> String {
    let colors = json!({
        "foreground": "#ffffff",
        "background": "#000000",
        "cursor": "#ffffff",
        "ansi": palette(),
    })
    .as_object()
    .unwrap()
    .clone();

    let mut root = serde_json::Map::new();
    if nested {
        root.insert("colors".to_string(), Value::Object(colors));
    } else {
        root.extend(colors);
    }
    root.extend(extra.as_object().unwrap().clone());
    serde_json::to_string(&Value::Object(root)).unwrap()
}

/// A theme with a field deleted, to prove the field is actually required.
fn theme_without(field: &str) -> String {
    let mut value: Value = serde_json::from_str(&theme(false, json!({"id": "sample"}))).unwrap();
    value.as_object_mut().unwrap().remove(field);
    serde_json::to_string(&value).unwrap()
}

fn refuse(body: &str) -> String {
    sanitize_theme(body, "sample").unwrap_err()
}

#[test]
fn accepts_ordinary_theme_ids() {
    for id in ["dracula-soft", "catppuccin-mocha", "nord", "tokyo-night-storm"] {
        assert!(is_valid_theme_id(id), "{id} should be valid");
    }
}

#[test]
fn rejects_ids_that_could_escape_the_directory() {
    for id in [
        "",
        "a",
        "en-",
        "-en",
        "a--b",
        "../etc/passwd",
        "a/b",
        "a\\b",
        "dracula.soft",
        "dracula_soft",
        "..",
        ".../x",
    ] {
        assert!(!is_valid_theme_id(id), "{id} should be rejected");
    }
    assert!(!is_valid_theme_id(&"x".repeat(MAX_ID_LEN + 1)));
}

/// The frontend's `normalizeColor` accepts a bare value, so this must too —
/// otherwise a theme the UI accepted would be refused by the server.
#[test]
fn a_colour_is_normalised_the_way_the_frontend_normalises_it() {
    assert_eq!(normalize_hex("#ABCDEF"), Some("#abcdef".to_string()));
    assert_eq!(normalize_hex("abcdef"), Some("#abcdef".to_string()));
    assert_eq!(normalize_hex("  #abc  "), Some("#aabbcc".to_string()));
    assert_eq!(normalize_hex("#FFF"), Some("#ffffff".to_string()));
}

#[test]
fn refuses_colours_that_are_not_hex() {
    for value in ["", "#", "zzzzzz", "#12345", "#1234567", "rgb(1,2,3)", "#12g456", "白色"] {
        assert_eq!(normalize_hex(value), None, "{value} should be rejected");
    }
}

#[test]
fn a_filename_is_reduced_to_its_id() {
    assert_eq!(theme_id_from_filename("dracula-soft.json"), "dracula-soft");
    assert_eq!(theme_id_from_filename("Dracula-Soft.CONF"), "Dracula-Soft");
    assert_eq!(theme_id_from_filename("C:\\fakepath\\nord.json"), "nord");
    assert_eq!(theme_id_from_filename("/tmp/nord.conf"), "nord");
    assert_eq!(theme_id_from_filename("nord"), "nord");
}

/// The property that matters is what would land on disk, not how it got
/// there: `sanitize_theme` rebuilds from known fields, so a prototype key
/// has nowhere to survive. This is the regression guard for that — it would
/// fail the day someone started forwarding unrecognised keys.
#[test]
fn a_theme_carrying_prototype_keys_is_rebuilt_without_them() {
    let poisoned = theme(
        true,
        json!({
            "__proto__": {"polluted": true},
            "constructor": "x",
            "name": "Poisoned",
        }),
    );
    // The nested object needs the poison too, which `extra` cannot reach.
    let mut value: Value = serde_json::from_str(&poisoned).unwrap();
    value["colors"]["__proto__"] = json!({"polluted": true});
    value["colors"]["prototype"] = json!("y");

    let theme = sanitize_theme(&serde_json::to_string(&value).unwrap(), "poisoned")
        .expect("should sanitize");
    let wire = serde_json::to_string(&theme).unwrap();

    assert!(!wire.contains("__proto__"), "still carries __proto__: {wire}");
    assert!(!wire.contains("prototype"));
    assert!(!wire.contains("polluted"));
    // The real content survived, so this is a rebuild and not a rejection.
    assert_eq!(theme.name, "Poisoned");
    assert_eq!(theme.colors.ansi[1], "#111111");
}

#[test]
fn structural_failures_are_refused_with_a_reason() {
    for (body, expected) in [
        ("not json".to_string(), "invalid JSON"),
        ("[]".to_string(), "must be a JSON object"),
        ("{}".to_string(), "missing `foreground`"),
        (theme(false, json!({"colors": 5})), "`colors` must be an object"),
        (theme(false, json!({"ansi": "x"})), "`ansi` must be an array"),
        (theme(false, json!({"foreground": 5})), "`foreground` must be a string"),
    ] {
        let error = refuse(&body);
        assert!(error.contains(expected), "body {body}: expected {expected:?}, got {error:?}");
    }
}

#[test]
fn a_missing_colour_is_refused_by_name() {
    for field in ["foreground", "background", "cursor", "ansi"] {
        let error = refuse(&theme_without(field));
        assert!(error.contains(field), "removing {field} gave {error:?}");
    }
}

/// Half a palette would render, but with the terminal's defaults in the
/// other half — which is not the theme the author shipped.
#[test]
fn a_palette_that_is_not_sixteen_colours_is_refused() {
    let full = palette();
    let full = full.as_array().unwrap();
    for count in [0, 15, 17] {
        // Cycled rather than truncated, so 17 really is 17 entries.
        let slots: Vec<Value> = (0..count).map(|i| full[i % full.len()].clone()).collect();
        let body = theme(false, json!({ "ansi": Value::Array(slots) }));
        let error = refuse(&body);
        assert!(error.contains("exactly 16"), "{count} colours gave {error:?}");
    }
}

#[test]
fn a_bad_colour_is_refused_rather_than_repaired() {
    assert!(
        refuse(&theme(false, json!({"foreground": "#zzzzzz"}))).contains("invalid `foreground`")
    );
    assert!(
        refuse(&theme(false, json!({"background": "rgb(0,0,0)"}))).contains("invalid `background`")
    );

    let mut slots = palette().as_array().unwrap().clone();
    slots[7] = json!("nope");
    let error = refuse(&theme(false, json!({ "ansi": Value::Array(slots) })));
    assert!(error.contains("invalid palette 7"), "got {error:?}");
}

#[test]
fn colours_may_sit_at_the_root_or_under_colors() {
    let flat = theme(false, json!({"name": "Flat"}));
    let nested = theme(true, json!({"name": "Nested"}));

    assert_eq!(sanitize_theme(&flat, "sample").unwrap().name, "Flat");
    assert_eq!(sanitize_theme(&nested, "sample").unwrap().name, "Nested");
}

#[test]
fn the_id_falls_back_to_the_filename_only_when_absent() {
    let body = theme(false, json!({"name": "No Id"}));

    assert_eq!(sanitize_theme(&body, "from-file").unwrap().id, "from-file");
    // An empty fallback is not a valid id, so the theme is refused rather
    // than written to a name-less file.
    assert!(sanitize_theme(&body, "").unwrap_err().contains("invalid theme id"));
}

#[test]
fn a_name_that_is_absent_falls_back_to_the_id() {
    let theme = sanitize_theme(&theme(false, json!({"id": "named"})), "sample").unwrap();
    assert_eq!(theme.name, "named");
}

#[test]
fn an_oversized_body_is_refused() {
    let huge = theme(false, json!({"name": "x".repeat(usize::try_from(MAX_THEME_BYTES).unwrap())}));
    assert!(refuse(&huge).contains("larger than"));
}

#[test]
fn a_name_or_version_that_is_too_long_is_refused() {
    let long_name = theme(false, json!({"name": "n".repeat(MAX_NAME_LEN + 1)}));
    assert!(refuse(&long_name).contains("longer than"));

    let long_version = theme(false, json!({"version": "1".repeat(MAX_VERSION_LEN + 1)}));
    assert!(refuse(&long_version).contains("`version` is longer than"));
}

#[test]
fn a_digest_is_the_lowercase_hex_sha256_of_the_bytes() {
    // The published SHA-256 of "abc".
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn a_registry_entry_needs_a_usable_id_and_an_http_url() {
    let entry = |id: &str, url: &str| RegistryTheme {
        id: id.to_string(),
        name: String::new(),
        version: None,
        min_app_version: None,
        url: url.to_string(),
        sha256: None,
    };

    assert!(is_offered(&entry("dracula-soft", "https://example.com/a.json")));
    assert!(is_offered(&entry("dracula-soft", "http://example.com/a.json")));
    assert!(!is_offered(&entry("../evil", "https://example.com/a.json")));
    assert!(!is_offered(&entry("dracula-soft", "file:///etc/passwd")));
    assert!(!is_offered(&entry("dracula-soft", "ftp://example.com/a.json")));
}

/// The registry wire format is camelCase and carries `sha256`, which must
/// not be echoed to a client that cannot check it.
#[test]
fn registry_entries_parse_but_do_not_leak_the_digest() {
    let document = json!({
        "schema": 1,
        "themes": [{
            "id": "dracula-soft",
            "name": "Dracula Soft",
            "version": "1.0.0",
            "minAppVersion": "0.28.0",
            "url": "https://example.com/d.json",
            "sha256": "deadbeef",
        }],
    });

    let index: RegistryIndex = serde_json::from_value(document).unwrap();
    assert_eq!(index.schema, REGISTRY_SCHEMA);

    let entry = &index.themes[0];
    assert_eq!(entry.min_app_version.as_deref(), Some("0.28.0"));
    assert_eq!(entry.sha256.as_deref(), Some("deadbeef"));

    let echoed = serde_json::to_value(entry).unwrap();
    assert_eq!(echoed["minAppVersion"], "0.28.0");
    assert!(echoed.get("sha256").is_none(), "digest must not be echoed: {echoed}");
}

/// A registry announcing a schema this build does not know is refused
/// rather than read hopefully — its entries might mean something else.
#[test]
fn a_registry_with_an_unknown_schema_is_refused() {
    let error =
        parse_registry("https://example.com/r.json", r#"{"schema":2,"themes":[]}"#).unwrap_err();
    assert!(error.contains("schema 2"), "got {error:?}");

    // Absent is not a version we can trust either.
    assert!(parse_registry("https://example.com/r.json", r#"{"themes":[]}"#).is_err());
    assert!(parse_registry("https://example.com/r.json", "not json").is_err());
}

/// A registry that omits an entry's optional fields still parses; only the
/// id and url are load-bearing.
#[test]
fn a_registry_entry_only_needs_an_id_and_a_url() {
    let document = json!({
        "schema": 1,
        "themes": [{"id": "nord", "url": "https://example.com/n.json"}],
    });

    let index: RegistryIndex = serde_json::from_value(document).unwrap();
    assert_eq!(index.themes.len(), 1);
    assert_eq!(index.themes[0].name, "");
    assert!(index.themes[0].version.is_none());
}
