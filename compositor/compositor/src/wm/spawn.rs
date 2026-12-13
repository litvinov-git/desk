//! Child processes.

use std::{os::unix::process::CommandExt, path::Path, process::Command};

use crate::state::State;

impl State {
    /// Runs a shell command inside this compositor. The shell exits at once, so
    /// no zombies are left behind.
    pub fn spawn(&self, command: &str) {
        self.spawn_with_token(command, None);
    }

    /// `spawn`, with an xdg-activation token for the program to show.
    pub(crate) fn spawn_with_token(&self, command: &str, token: Option<&str>) {
        let mut shell = Command::new("sh");
        shell.arg("-c").arg(format!("{{ {command}; }} &"));
        self.set_client_env(&mut shell);
        if let Some(token) = token {
            shell.env("XDG_ACTIVATION_TOKEN", token);
        }
        if let Err(err) = shell.status() {
            tracing::warn!(?err, command, "failed to spawn");
        }
    }

    pub(crate) fn set_client_env(&self, command: &mut Command) {
        // The compositor blocks the signals it listens for; programs must not
        // inherit that.
        // Safety: only async-signal-safe functions run between fork and exec.
        unsafe {
            command.pre_exec(|| {
                let mut none = std::mem::zeroed();
                libc::sigemptyset(&mut none);
                libc::sigprocmask(libc::SIG_SETMASK, &none, std::ptr::null_mut());
                Ok(())
            });
        }
        command.env("WAYLAND_DISPLAY", &self.socket_name);
        command.env("XDG_SESSION_TYPE", "wayland");
        command.env("XDG_CURRENT_DESKTOP", "compositor");
        // Not one that this compositor was started with.
        command.env_remove("XDG_ACTIVATION_TOKEN");
        // Never the socket of a session this one runs inside of.
        match self.ipc.path() {
            Some(path) => command.env("COMPOSITOR_SOCKET", path),
            None => command.env_remove("COMPOSITOR_SOCKET"),
        };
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
