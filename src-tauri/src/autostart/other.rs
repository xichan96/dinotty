#[allow(
    clippy::wildcard_imports,
    reason = "platform backend reuses the parent module's shared autostart types"
)]
use super::*;

pub(super) fn backend() -> Result<Box<dyn AutostartBackend>, String> {
    Err("autostart is unsupported on this platform".into())
}

pub(super) fn capability(_tray_available: Option<bool>) -> Capability {
    Capability::unsupported(AutostartSupportReason::UnsupportedPlatform)
}

pub(super) fn targets_equal(_candidate: &AutostartTarget, _registered: &Path) -> bool {
    false
}
