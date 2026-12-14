//! What shows the hub's card: a datagram to the running hub's own socket, sent by `hub mini` and by the compositor,
//! which saves starting a program for it. Not part of the compositor's socket protocol.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

/// The socket of the hub of the Wayland display `display`, in the runtime directory.
pub fn card_socket(runtime_dir: &Path, display: &OsStr) -> PathBuf {
    let display = display.to_string_lossy().replace('/', "_");
    runtime_dir.join(format!("hub-{display}.sock"))
}

/// `mini [pane]`, and on a line of its own the xdg-activation token.
pub fn card_message(pane: Option<&str>, token: Option<&str>) -> String {
    format!(
        "mini {}\n{}",
        pane.unwrap_or_default(),
        token.unwrap_or_default()
    )
}
