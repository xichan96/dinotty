//! PTY output sniffing and workspace cwd accessors.

use super::{cwd, CwdState, Session};
use std::path::PathBuf;

impl Session {
    pub fn on_pty_output(&self, data: &[u8]) {
        if matches!(self.shell_launch_kind, crate::platform::shell::ShellLaunchKind::Wsl { .. }) {
            return;
        }
        let default_home = crate::platform::shell::home_dir();
        let remote_home_guard =
            self.remote_home.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let home = remote_home_guard.as_ref().unwrap_or(&default_home);
        let mut state = self.cwd_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let CwdState { ref mut cwd, ref mut host_cwd, ref mut sniff_buf } = *state;
        cwd::sniff_cwd_from_title_osc(sniff_buf, data, home, cwd, self.ssh_params.is_none());
        if self.ssh_params.is_none() {
            *host_cwd = Some(cwd.clone());
        }
    }

    #[must_use]
    pub fn host_cwd(&self) -> Option<PathBuf> {
        self.cwd_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).host_cwd.clone()
    }

    #[must_use]
    pub fn cwd_for_workspace(&self) -> Option<PathBuf> {
        let state = self.cwd_state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.ssh_params.is_some() {
            Some(state.cwd.clone())
        } else {
            state.host_cwd.clone()
        }
    }
}
