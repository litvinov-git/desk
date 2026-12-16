//! What the desktop's own programs are asked to do: opening a link, sounding the bell.

use std::{
    io,
    process::{Command, Stdio},
    thread,
};

/// Through `xdg-open`, as any desktop has it. The link begins with a scheme, so it is no option.
pub fn open(link: &str, token: Option<&str>) {
    let mut command = Command::new("xdg-open");
    command.arg(link);
    if let Some(token) = token {
        command.env("XDG_ACTIVATION_TOKEN", token);
    }
    start(command);
}

/// The sound theme's bell, through libcanberra.
pub fn bell() {
    let mut command = Command::new("canberra-gtk-play");
    command.args(["-i", "bell"]);
    start(command);
}

fn start(mut command: Command) {
    match command.stdin(Stdio::null()).stdout(Stdio::null()).spawn() {
        // Waited for, lest it stay a zombie in a server.
        Ok(mut child) => {
            thread::spawn(move || child.wait());
        }
        // Without the program there is no sound, and nothing to say at every bell.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => eprintln!("desk-term: {}: {error}", command.get_program().display()),
    }
}
