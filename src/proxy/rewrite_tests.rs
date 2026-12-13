use super::*;

fn target(relay_prefix: &str) -> InternalTarget {
    let segment = crate::proxy::encode_preview_target("https", "10.0.0.5", 443);
    InternalTarget {
        scheme: "https".into(),
        host: "10.0.0.5".into(),
        port: 443,
        prefix: format!("{relay_prefix}/preview/{segment}"),
        relay_prefix: relay_prefix.into(),
    }
}

fn https_mode() -> RewriteMode {
    RewriteMode::Internal(target(""))
}

fn prefix(mode: &RewriteMode) -> String {
    match mode {
        RewriteMode::Internal(t) => t.prefix.clone(),
        RewriteMode::External => unreachable!(),
    }
}

/// Vite lazy chunks are addressed by `"/" + dep` at runtime. The dep map
/// must already carry the preview prefix, or every dynamic import 404s at
/// the Dinotty origin and the SPA never mounts.
#[test]
fn vite_dep_map_gets_the_preview_prefix() {
    let js = r#"const __vite__mapDeps=(i,m=__vite__mapDeps,d=(m.f||(m.f=["assets/a.js",'assets/b.css'])))=>i.map(i=>d[i]);"#;
    let mode = https_mode();
    let out = rewrite_js_imports(js, &mode);
    let dep = prefix(&mode).trim_start_matches('/').to_string();
    assert!(out.contains(&format!("\"{dep}/assets/a.js\"")), "{out}");
    assert!(out.contains(&format!("'{dep}/assets/b.css'")), "{out}");
}

/// Without the Vite map marker the rewrite would be too broad; ordinary
/// "assets/..." strings must survive untouched.
#[test]
fn bare_assets_strings_are_left_alone_without_vite_map() {
    let js = r#"const x = "assets/keep.js";"#;
    assert_eq!(rewrite_js_imports(js, &https_mode()), js);
}

#[test]
fn absolute_js_imports_carry_the_prefix() {
    let js = r#"import x from "/assets/a.js";"#;
    let mode = https_mode();
    let out = rewrite_js_imports(js, &mode);
    assert!(out.contains(&format!("from \"{}/assets/a.js\"", prefix(&mode))), "{out}");
}

#[test]
fn internal_rewrites_keep_the_resource_scheme() {
    let out =
        rewrite_url("http://10.0.0.5/plain.js", "https://10.0.0.5:443/", &https_mode()).unwrap();
    let http_segment = crate::proxy::encode_preview_target("http", "10.0.0.5", 80);
    assert_eq!(out, format!("/preview/{http_segment}/plain.js"));
}

/// The upstream's path is part of the base, not the target root: an app
/// mounted at `/slaves/x/` that says `logo.png` means `/slaves/x/logo.png`.
#[test]
fn relative_urls_resolve_against_the_document_path() {
    let out = rewrite_url(
        "logo.png",
        "http://10.70.11.20:8089/slaves/abc/workflow-manage",
        &RewriteMode::Internal(InternalTarget {
            scheme: "http".into(),
            host: "10.70.11.20".into(),
            port: 8089,
            prefix: "/preview/seg".into(),
            relay_prefix: String::new(),
        }),
    )
    .unwrap();
    assert_eq!(out, "/preview/seg/slaves/abc/logo.png");
}

/// Through the hub relay every rewritten URL must stay under `/__srv/<id>`,
/// including the prefixes built for a different scheme or port.
#[test]
fn relayed_rewrites_keep_the_relay_prefix() {
    let mode = RewriteMode::Internal(target("/__srv/abc"));
    let out = rewrite_url("http://10.0.0.5/plain.js", "https://10.0.0.5:443/", &mode).unwrap();
    let http_segment = crate::proxy::encode_preview_target("http", "10.0.0.5", 80);
    assert_eq!(out, format!("/__srv/abc/preview/{http_segment}/plain.js"));
}

/// Vite injects its dev React refresh preamble as an inline module script.
/// The response-level JS rewriter never sees inline document scripts, so
/// its root-absolute import must be prefixed here. Otherwise the preamble
/// 401s at the Dinotty origin and every JSX module throws "can't detect
/// preamble".
#[test]
fn inline_module_imports_carry_the_prefix() {
    let html = r#"<html><head><script type="module">import { injectIntoGlobalHook } from "/@react-refresh";
injectIntoGlobalHook(window);
window.$RefreshReg$ = () => {};</script></head><body></body></html>"#;
    let mode = https_mode();
    let out = rewrite_html_urls(html, "http://127.0.0.1:5173/", &mode);
    assert!(out.contains(&format!("from \"{}/@react-refresh\"", prefix(&mode))), "{out}");
}

/// Classic inline scripts cannot import statically and JSON payloads must
/// not be touched; external module scripts are already covered by the
/// attribute rewriter and must not be processed twice.
#[test]
fn only_inline_module_scripts_are_rewritten() {
    let mode = https_mode();
    let html = concat!(
        r#"<script>var s = 'import("/keep.js")';</script>"#,
        r#"<script type="application/json">{"url":"/keep.json"}</script>"#,
        r#"<script type="module" src="/main.tsx"></script>"#,
        r#"<script type="module">import "/go.js";</script>"#,
        r#"<script type=module>import "/unquoted.js";</script>"#,
    );
    let out = rewrite_html_urls(html, "https://10.0.0.5:443/", &mode);
    let p = prefix(&mode);
    assert!(out.contains(r#"import("/keep.js")"#), "{out}");
    assert!(out.contains(r#""/keep.json""#), "{out}");
    assert!(out.contains(&format!(r#"src="{p}/main.tsx""#)), "{out}");
    assert!(out.contains(&format!(r#"import "{p}/go.js""#)), "{out}");
    assert!(out.contains(&format!(r#"import "{p}/unquoted.js""#)), "{out}");
}
