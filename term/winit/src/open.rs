//! Handing a link to whatever the desktop opens it with.

use std::{
    process::{Command, Stdio},
    thread,
};

/// Through `xdg-open`, as any desktop has it. The link begins with a scheme, so it is no option.
pub fn link(link: &str, token: Option<&str>) {
    let mut command = Command::new("xdg-open");
    command.arg(link).stdin(Stdio::null()).stdout(Stdio::null());
    if let Some(token) = token {
        command.env("XDG_ACTIVATION_TOKEN", token);
    }
    match command.spawn() {
        // Waited for, lest it stay a zombie in a server.
        Ok(mut child) => {
            thread::spawn(move || child.wait());
        }
        Err(error) => eprintln!("desk-term: xdg-open: {error}"),
    }
}
