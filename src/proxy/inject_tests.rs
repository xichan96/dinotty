use super::INJECT_SCRIPT_INTERNAL;

/// The harness-style loader creates `<script>` elements at runtime with
/// root-absolute `src="/plugins/..."`. `<base href>` does not apply to
/// root-absolute URLs and the server-side HTML rewriter never sees
/// runtime-created elements, so the only thing that can fix those is a
/// client-side hook on the script `src` setter.
#[test]
fn hooks_script_src_and_set_attribute() {
    assert!(
        INJECT_SCRIPT_INTERNAL.contains("hookProp(HTMLScriptElement,'src')"),
        "script src setter hook missing: runtime-injected /plugins/*.js would 404"
    );
    assert!(
        INJECT_SCRIPT_INTERNAL.contains("Element.prototype.setAttribute"),
        "setAttribute('src', ...) hook missing"
    );
}

/// A caller may hand the hooks an already-prefixed path (the proxy's own
/// click handler rewrites first). Returning that form keeps the request on
/// the proxy; dropping it (the old `return null`) makes XHR/fetch/img use
/// the raw `/api/...` path, which hits Dinotty's own server instead of the
/// previewed app.
#[test]
fn shimmed_paths_are_kept_instead_of_dropped() {
    assert!(
        INJECT_SCRIPT_INTERNAL
            .contains("if(p.pathname.indexOf(prefix)===0)return p.pathname+p.search+p.hash;"),
        "rewrite() must return the shim-prefixed path, not null"
    );
    assert!(
        INJECT_SCRIPT_INTERNAL.contains("u.pathname.startsWith(pp)?u.pathname+u.search+u.hash"),
        "img/srcset setters must accept the shim-prefixed path"
    );
}

/// A history-mode SPA renders its own 404 when `location.pathname` carries
/// the proxy prefix. Before the app's module scripts run, the document URL
/// must be rewritten to the upstream path, and the prefix must survive as
/// a constant (the URL no longer contains it).
#[test]
fn document_path_is_virtualized_before_the_app_boots() {
    assert!(
        INJECT_SCRIPT_INTERNAL.contains(
            "history.replaceState(history.state,'',APP_PATH+clean(location.search)+location.hash)"
        ),
        "the injected script must strip the proxy prefix from the document URL"
    );
    assert!(
        INJECT_SCRIPT_INTERNAL.contains("window.__dinotty_virtual_path=true"),
        "the shell needs a marker to tell a virtualized preview document apart"
    );
    assert!(
        INJECT_SCRIPT_INTERNAL.contains(
            "function proxyPrefix(){\nreturn String(PREFIX||'').replace(/\\/+$/,'')+'/';"
        ),
        "the prefix must come from the injected constant, not from location"
    );
}

/// Navigation sync must report the upstream URL, built from the constants
/// (the document URL is virtual and no longer names the target).
#[test]
fn navigate_sync_handles_scheme_and_port() {
    assert!(
        INJECT_SCRIPT_INTERNAL.contains("var real=SCHEME+'://'+HOST+':'+PORT+p"),
        "notifyNav must report the real upstream origin"
    );
    assert!(
        INJECT_SCRIPT_INTERNAL.contains("function cleanSearch(s)"),
        "the cache buster must not leak into the upstream URL"
    );
}

/// Same-origin URLs are the app's own origin because the document URL is
/// virtual. They must keep the page's target instead of being dialed as
/// Dinotty's localhost.
#[test]
fn same_origin_urls_keep_the_page_target() {
    assert!(
        INJECT_SCRIPT_INTERNAL
            .contains("if(p.origin===location.origin){\n// The document URL is virtual"),
        "rewrite() must map same-origin URLs to the page target"
    );
}

/// `fixAbs` must stay pure string manipulation. Element setters are also
/// fed already-prefixed paths (the proxy's own click handler rewrites a
/// link before the browser follows it), and a `new URL(...)` inside
/// `fixAbs` would see that prefixed pathname, conclude no rewrite was
/// needed, and silently return the 404-ing URL.
#[test]
fn fix_abs_does_not_depend_on_url_shim() {
    let start = INJECT_SCRIPT_INTERNAL
        .find("function fixAbs(")
        .expect("fixAbs helper missing from inject script");
    let body = &INJECT_SCRIPT_INTERNAL[start..];
    let end = body.find("\nfunction ").unwrap_or(body.len());
    let body = &body[..end];
    assert!(
        !body.contains("new URL("),
        "fixAbs must not use new URL(): an already-prefixed pathname would \
         defeat the rewrite"
    );
}

/// `window.URL` must stay native. Shimming it to prefix same-origin
/// pathnames also rewrites the URLs a history-mode router builds for
/// itself: the app then calls `history.replaceState` with
/// `/preview/<seg>/route`, sees the proxy prefix as its own route, and
/// renders its 404 page. Resource URLs are handled by the fetch/XHR/
/// element hooks instead.
#[test]
fn window_url_is_not_shimmed() {
    assert!(
        !INJECT_SCRIPT_INTERNAL.contains("window.URL="),
        "a global URL shim corrupts history-mode routing"
    );
}

/// A path that still carries the proxy prefix must be reported with its
/// leading slash: `scheme://host:port` + `slaves/x` is not a URL. The
/// preview shell turns an unparsable URL into an `/api/proxy` route, so
/// this bug showed up as a wrong address box.
#[test]
fn nav_paths_keep_their_leading_slash() {
    assert!(
        INJECT_SCRIPT_INTERNAL.contains("if(p.indexOf(pp)===0)p='/'+p.slice(pp.length);"),
        "stripping the prefix must not eat the path's leading slash"
    );
}
