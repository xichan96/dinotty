use portable_pty::CommandBuilder;

use super::{command_path_fallbacks, configure_terminal_environment, path_with_fallbacks};

#[cfg(not(windows))]
use super::{default_utf8_locale, locale_plan_for_platform, LocalePlan};

#[cfg(not(windows))]
#[test]
fn locale_preserves_explicit_locale_precedence() {
    for (all, ctype, lang) in [
        (Some("C"), Some("zh_CN.UTF-8"), Some("en_US.UTF-8")),
        (Some("POSIX"), None, None),
        (None, Some("zh_CN.GB18030"), Some("en_US.UTF-8")),
        (None, None, Some("en_US.ISO8859-1")),
    ] {
        assert_eq!(
            locale_plan_for_platform(all, ctype, lang, true),
            LocalePlan {
                remove_lc_all: false,
                remove_lc_ctype: false,
                remove_lang: false,
                set_lang: false
            }
        );
    }
}

#[cfg(not(windows))]
#[test]
fn locale_replaces_only_darwins_unsupported_c_utf8() {
    assert_eq!(
        locale_plan_for_platform(None, Some("C.UTF-8"), None, true),
        LocalePlan {
            remove_lc_all: false,
            remove_lc_ctype: true,
            remove_lang: false,
            set_lang: true
        }
    );
    assert_eq!(
        locale_plan_for_platform(None, Some("C.UTF-8"), None, false),
        LocalePlan {
            remove_lc_all: false,
            remove_lc_ctype: false,
            remove_lang: false,
            set_lang: false
        }
    );
}

#[cfg(not(windows))]
#[test]
fn locale_defaults_when_every_locale_is_missing_or_invalid() {
    assert_eq!(
        locale_plan_for_platform(Some("C.UTF8"), Some("C.UTF-8"), Some("C.UTF-8"), true),
        LocalePlan {
            remove_lc_all: true,
            remove_lc_ctype: true,
            remove_lang: true,
            set_lang: true
        }
    );
    assert_eq!(
        locale_plan_for_platform(None, None, None, true),
        LocalePlan {
            remove_lc_all: false,
            remove_lc_ctype: false,
            remove_lang: false,
            set_lang: true
        }
    );
}

#[test]
fn path_deduplication_preserves_order() {
    assert_eq!(
        path_with_fallbacks(
            "/usr/bin:/opt/homebrew/bin:/usr/bin::",
            &["/opt/homebrew/bin", "/usr/local/bin"]
        ),
        "/usr/bin:/opt/homebrew/bin::/usr/local/bin"
    );
}

#[test]
fn command_path_fallbacks_include_npm_global_bin() {
    let fallbacks = command_path_fallbacks("/home/tester");
    assert!(fallbacks.iter().any(|entry| entry == "/home/tester/.npm-global/bin"));
    assert!(fallbacks.iter().any(|entry| entry == "/home/tester/Library/pnpm"));
    assert!(fallbacks.iter().any(|entry| entry == "/home/tester/.local/share/pnpm"));
}

#[test]
fn terminal_metadata_is_applied_to_the_child_environment() {
    let mut cmd = CommandBuilder::new("sh");
    cmd.env_clear();
    configure_terminal_environment(&mut cmd);

    assert_eq!(cmd.get_env("TERM").unwrap(), "xterm-256color");
    assert_eq!(cmd.get_env("COLORTERM").unwrap(), "truecolor");
    assert_eq!(cmd.get_env("TERM_PROGRAM").unwrap(), "dinotty");
    assert_eq!(cmd.get_env("TERM_PROGRAM_VERSION").unwrap(), env!("CARGO_PKG_VERSION"));
    assert_eq!(cmd.get_env("DINOTTY_IMAGE_PROTOCOL").unwrap(), "iterm2");
    assert_eq!(cmd.get_env("LC_TERMINAL").unwrap(), "iTerm2");

    #[cfg(not(windows))]
    assert_eq!(cmd.get_env("LANG").unwrap(), default_utf8_locale());
}

#[cfg(not(windows))]
#[test]
fn terminal_environment_preserves_explicit_lc_all() {
    let mut cmd = CommandBuilder::new("sh");
    cmd.env_clear();
    cmd.env("LC_ALL", "C");
    configure_terminal_environment(&mut cmd);

    assert_eq!(cmd.get_env("LC_ALL").unwrap(), "C");
    assert!(cmd.get_env("LANG").is_none());
}
