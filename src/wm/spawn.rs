//! Child processes.

use std::{path::Path, process::Command};

use crate::state::State;

impl State {
    /// Runs a shell command inside this compositor. The shell exits at once, so
    /// no zombies are left behind.
    pub fn spawn(&self, command: &str) {
        let mut shell = Command::new("sh");
        shell.arg("-c").arg(format!("{{ {command}; }} &"));
        self.set_client_env(&mut shell);
        if let Err(err) = shell.status() {
            tracing::warn!(?err, command, "failed to spawn");
        }
    }

    fn set_client_env(&self, command: &mut Command) {
        command.env("WAYLAND_DISPLAY", &self.socket_name);
        command.env("XDG_SESSION_TYPE", "wayland");
        command.env("XDG_CURRENT_DESKTOP", "compositor");
        match &self.x_display {
            Some(display) => command.env("DISPLAY", display),
            None => command.env_remove("DISPLAY"),
        };
    }

    /// X11 applications are served by xwayland-satellite on a free display
    /// number.
    pub fn start_xwayland(&mut self) {
        let free = (0..64).find(|n| {
            !Path::new(&format!("/tmp/.X11-unix/X{n}")).exists()
                && !Path::new(&format!("/tmp/.X{n}-lock")).exists()
        });
        let Some(number) = free else {
            return;
        };
        let display = format!(":{number}");
        let mut command = Command::new("xwayland-satellite");
        command.arg(&display);
        self.set_client_env(&mut command);
        match command.spawn() {
            Ok(child) => {
                self.x_display = Some(display);
                self.xwayland = Some(child);
            }
            Err(err) => {
                tracing::warn!(
                    ?err,
                    "X11 applications will not work: no xwayland-satellite"
                )
            }
        }
    }

    pub fn stop_xwayland(&mut self) {
        if let Some(mut child) = self.xwayland.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
