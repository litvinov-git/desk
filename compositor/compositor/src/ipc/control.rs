//! The commands that need a grant: `docs/control.md`. Each of them looks up
//! who is asking afresh, from the connection's process, and refuses while the
//! session is locked.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

use protocol::{ErrorCode, Geometry, Reply, Scope, WindowInfo};
use smithay::{
    backend::input::{InputTime, KeyState},
    desktop::Window,
    input::keyboard::{FilterResult, Keycode},
    utils::SERIAL_COUNTER,
    wayland::compositor::with_states,
    wayland::shell::xdg::XdgToplevelSurfaceData,
};

use super::{
    grants::{self, NewGrant, Pidfd},
    prompt::Wanted,
};
use crate::state::State;

/// Longest key sequence and program line a request may carry.
const MAX_KEYS: usize = 16;
const MAX_ARGV: usize = 64;
/// Longest claimed command of a grant request, in bytes.
const MAX_COMMAND: usize = 16 * 1024;

struct WindowId(u64);
static NEXT_WINDOW: AtomicU64 = AtomicU64::new(1);

pub(super) fn window_id(window: &Window) -> u64 {
    window
        .user_data()
        .get_or_insert_threadsafe(|| WindowId(NEXT_WINDOW.fetch_add(1, Ordering::Relaxed)))
        .0
}

/// Who is asking, as far as the grants are concerned.
pub(super) struct Caller {
    grant: u64,
    scopes: Vec<Scope>,
    expires: Option<Instant>,
}

fn denied(id: u64, msg: impl Into<String>) -> Reply {
    Reply::err(id, ErrorCode::Denied, msg)
}

impl State {
    pub(super) fn ipc_peer(&self, client: u64) -> Option<&Pidfd> {
        self.ipc.clients.get(&client)?.peer.as_ref()
    }

    /// The caller's grant, if it has one.
    fn ipc_caller(&mut self, client: u64) -> Option<Caller> {
        self.ipc.grants.prune();
        let peer = self.ipc_peer(client)?;
        let grant = self.ipc.grants.effective(peer)?;
        Some(Caller {
            grant: grant.id,
            scopes: grant.scopes.clone(),
            expires: grant.expires,
        })
    }

    /// The caller, if it may use `scope` now.
    pub(super) fn ipc_need(
        &mut self,
        client: u64,
        id: u64,
        scope: Option<Scope>,
    ) -> Result<Caller, Reply> {
        if !self.ipc.grants.enabled {
            return Err(denied(id, "grants are off on this machine"));
        }
        if self.lock.is_locked() {
            return Err(Reply::err(id, ErrorCode::Failed, "the session is locked"));
        }
        let Some(caller) = self.ipc_caller(client) else {
            return Err(denied(
                id,
                "this process has no grant: the user can give one with `cctl allow`",
            ));
        };
        match scope {
            Some(scope) if !caller.scopes.contains(&scope) => Err(denied(
                id,
                format!("the grant does not have the \"{}\" scope", scope.name()),
            )),
            _ => Ok(caller),
        }
    }

    /// Handles the commands that are not safe for everyone.
    pub(super) fn ipc_control(&mut self, client: u64, request: protocol::Request) -> Option<Reply> {
        use protocol::Command as C;
        let id = request.id;
        let reply = match request.command {
            C::Grant {
                scopes,
                ttl,
                pid,
                descendants,
                command,
            } => {
                return self.ipc_grant(client, id, scopes, ttl, pid, descendants, command);
            }
            C::Grants => {
                self.ipc.grants.prune();
                Reply::ok(id, &self.ipc.grants.infos())
            }
            C::Delegate {
                pid,
                scopes,
                ttl,
                descendants,
            } => self.ipc_delegate(client, id, scopes, ttl, pid, descendants),
            C::Revoke { grant } => self.ipc_revoke(client, id, grant),
            C::Can { scope } => match self.ipc_need(client, id, Some(scope)) {
                Ok(_) => Reply::done(id),
                Err(reply) => reply,
            },
            C::Windows => match self.ipc_need(client, id, Some(Scope::Inspect)) {
                Ok(_) => Reply::ok(id, &self.ipc_windows()),
                Err(reply) => reply,
            },
            C::FocusWindow { window } => self.ipc_window_op(client, id, window, None, false),
            C::CloseWindow { window } => self.ipc_window_op(client, id, window, None, true),
            C::MoveWindow { window, workspace } => {
                self.ipc_window_op(client, id, window, Some(workspace), false)
            }
            C::Spawn { argv } => self.ipc_spawn(client, id, argv),
            C::Key { keys } => self.ipc_key(client, id, keys),
            C::PointerMove { x, y, window } => self.ipc_pointer_move(client, id, (x, y), window),
            C::Click {
                x,
                y,
                button,
                count,
                window,
            } => self.ipc_click(client, id, (x, y), button, count, window),
            C::Scroll {
                x,
                y,
                dx,
                dy,
                window,
            } => self.ipc_scroll(client, id, (x, y), (dx, dy), window),
            C::Drag {
                points,
                button,
                window,
            } => return self.ipc_drag(client, id, points, button, window),
            // The rest are answered by `commands`.
            _ => Reply::err(id, ErrorCode::Failed, "not a control command"),
        };
        Some(reply)
    }

    /// A variable that steers testing, honoured only by a debug build of a
    /// nested compositor: it never changes anything on a real session.
    pub(super) fn dev_env(&self, name: &str) -> Option<std::ffi::OsString> {
        let nested = matches!(self.backend, Some(crate::backend::Backend::Winit(_)));
        (cfg!(debug_assertions) && nested)
            .then(|| std::env::var_os(name))
            .flatten()
    }

    /// Answers at once, or with `None` when the user is being asked.
    #[allow(clippy::too_many_arguments)]
    fn ipc_grant(
        &mut self,
        client: u64,
        id: u64,
        scopes: Vec<Scope>,
        ttl: Option<u64>,
        pid: u32,
        descendants: bool,
        command: Vec<String>,
    ) -> Option<Reply> {
        match self.ipc_wanted(client, id, scopes, ttl, pid, descendants, &command) {
            Err(reply) => Some(reply),
            Ok(wanted)
                if self
                    .dev_env("COMPOSITOR_DEV_GRANTS")
                    .is_some_and(|v| v == "1") =>
            {
                tracing::warn!("a grant was approved without a prompt (debug build, nested)");
                Some(self.ipc_add_grant(id, wanted))
            }
            Ok(wanted) => self.ipc_prompt(client, id, wanted, command).err(),
        }
    }

    /// The grant asked for, if it may be asked for at all.
    #[allow(clippy::too_many_arguments)]
    fn ipc_wanted(
        &mut self,
        client: u64,
        id: u64,
        scopes: Vec<Scope>,
        ttl: Option<u64>,
        pid: u32,
        descendants: bool,
        command: &[String],
    ) -> Result<Wanted, Reply> {
        if command.len() > MAX_ARGV || command.iter().map(String::len).sum::<usize>() > MAX_COMMAND
        {
            return Err(Reply::err(
                id,
                ErrorCode::BadArguments,
                "the command is too long",
            ));
        }
        if !self.ipc.grants.enabled {
            return Err(denied(id, "grants are off on this machine"));
        }
        if self.lock.is_locked() {
            return Err(Reply::err(id, ErrorCode::Failed, "the session is locked"));
        }
        if scopes.is_empty() {
            return Err(Reply::err(id, ErrorCode::BadArguments, "no scopes"));
        }
        let Some(peer) = self.ipc_peer(client) else {
            return Err(denied(id, "cannot tell which process this is"));
        };
        let target = match Pidfd::open(pid) {
            Ok(target) => target,
            Err(err) => {
                return Err(Reply::err(
                    id,
                    ErrorCode::NotFound,
                    format!("no process {pid}: {err}"),
                ));
            }
        };
        // Never the compositor, init, or a process of another user.
        let mine = std::fs::metadata(format!("/proc/{pid}"))
            .is_ok_and(|m| std::os::unix::fs::MetadataExt::uid(&m) == super::socket::euid());
        if pid <= 1 || pid == std::process::id() || !mine {
            return Err(denied(
                id,
                "no grant for the compositor, init or another user's process",
            ));
        }
        // Only for the requester, what it started, or what started it.
        let related = (|| -> std::io::Result<bool> {
            let key = target.key()?;
            Ok(peer.lineage()?.contains(&key) || target.lineage()?.contains(&peer.key()?))
        })();
        if !related.unwrap_or(false) {
            return Err(denied(
                id,
                "a grant is for the requester, its descendants or its ancestors",
            ));
        }
        Ok(Wanted {
            target,
            scopes,
            ttl,
            descendants,
        })
    }

    fn ipc_delegate(
        &mut self,
        client: u64,
        id: u64,
        scopes: Vec<Scope>,
        ttl: Option<u64>,
        pid: u32,
        descendants: bool,
    ) -> Reply {
        let caller = match self.ipc_need(client, id, None) {
            Ok(caller) => caller,
            Err(reply) => return reply,
        };
        if scopes.is_empty() || scopes.iter().any(|s| !caller.scopes.contains(s)) {
            return denied(
                id,
                "a delegation may not have more scopes than the delegator",
            );
        }
        // Never longer than what it comes from.
        let mut expires = grants::expiry(ttl);
        if let Some(limit) = caller.expires {
            expires = Some(expires.map_or(limit, |t| t.min(limit)));
        }
        let Some(peer) = self.ipc_peer(client) else {
            return denied(id, "cannot tell which process this is");
        };
        let target = match Pidfd::open(pid) {
            Ok(target) => target,
            Err(err) => {
                return Reply::err(id, ErrorCode::NotFound, format!("no process {pid}: {err}"));
            }
        };
        // The target must be below the requester, and not the requester itself.
        let below = (|| -> std::io::Result<bool> {
            let me = peer.key()?;
            Ok(target.lineage()?.iter().skip(1).any(|k| *k == me))
        })();
        if !below.unwrap_or(false) {
            return denied(id, "a delegation is for descendants of the requester only");
        }
        let added = self.ipc.grants.add(NewGrant {
            parent: Some(caller.grant),
            pidfd: target,
            scopes,
            descendants,
            expires,
            startup: false,
        });
        match added {
            Ok(grant) => Reply::ok(id, &grant),
            Err(err) => Reply::err(id, ErrorCode::Failed, err.to_string()),
        }
    }

    fn ipc_revoke(&mut self, client: u64, id: u64, grant: Option<u64>) -> Reply {
        self.ipc.grants.prune();
        let grant = match grant {
            Some(grant) => grant,
            None => match self.ipc_caller(client) {
                Some(caller) => caller.grant,
                None => return denied(id, "this process has no grant to revoke"),
            },
        };
        if self.ipc.grants.get(grant).is_none() {
            return Reply::err(id, ErrorCode::NotFound, format!("no grant {grant}"));
        }
        let gone = self.ipc.grants.revoke(grant);
        Reply::ok(id, &gone)
    }

    fn ipc_windows(&self) -> Vec<WindowInfo> {
        let focused = self.focused_window();
        let current = self.workspaces.current();
        let mut placed = Vec::new();
        for monitor in 0..self.outputs.len() {
            placed.extend(self.visible(monitor));
        }
        let mut list = Vec::new();
        for (index, ws) in self.workspaces.list.iter().enumerate() {
            let shown = self.workspaces.monitor_of(index).is_some();
            for window in ws.windows() {
                let toplevel = window.toplevel();
                let title = toplevel.and_then(|t| {
                    with_states(t.wl_surface(), |states| {
                        states
                            .data_map
                            .get::<XdgToplevelSurfaceData>()?
                            .lock()
                            .ok()?
                            .title
                            .clone()
                    })
                });
                let geometry = placed.iter().find(|p| p.window == *window).map(|p| {
                    let area = p.content();
                    Geometry {
                        x: area.loc.x,
                        y: area.loc.y,
                        w: area.size.w,
                        h: area.size.h,
                    }
                });
                list.push(WindowInfo {
                    id: window_id(window),
                    app_id: toplevel.and_then(crate::wm::app_id),
                    title,
                    workspace: ws.name.to_string(),
                    focused: index == current && focused.as_ref() == Some(window),
                    shown,
                    geometry,
                });
            }
        }
        list
    }

    fn ipc_window_op(
        &mut self,
        client: u64,
        id: u64,
        window: u64,
        move_to: Option<String>,
        close: bool,
    ) -> Reply {
        if let Err(reply) = self.ipc_need(client, id, Some(Scope::Windows)) {
            return reply;
        }
        let Some(found) = self
            .workspaces
            .windows()
            .find(|w| window_id(w) == window)
            .cloned()
        else {
            return Reply::err(id, ErrorCode::NotFound, format!("no window {window}"));
        };
        if close {
            if let Some(toplevel) = found.toplevel() {
                toplevel.send_close();
            }
            return Reply::done(id);
        }
        let destination = match &move_to {
            Some(name) => match self.workspaces.list.iter().position(|ws| ws.name == name) {
                Some(index) => Some(index),
                None => {
                    return Reply::err(
                        id,
                        ErrorCode::NotFound,
                        format!("no workspace \"{}\"", name.escape_debug()),
                    );
                }
            },
            None => None,
        };
        if let Some(ws) = self.workspaces.find(&found) {
            self.show_workspace(ws);
        }
        self.focus_window(&found);
        if let Some(index) = destination {
            self.move_to_workspace(index);
        }
        Reply::done(id)
    }

    fn ipc_spawn(&mut self, client: u64, id: u64, argv: Vec<String>) -> Reply {
        if let Err(reply) = self.ipc_need(client, id, Some(Scope::Spawn)) {
            return reply;
        }
        if argv.is_empty() || argv.len() > MAX_ARGV || argv.iter().any(|a| a.contains('\0')) {
            return Reply::err(
                id,
                ErrorCode::BadArguments,
                "a program and up to 64 arguments",
            );
        }
        // The shell only detaches the program, so that nothing stays a zombie;
        // the program and its arguments are its own arguments, never parsed.
        let mut shell = std::process::Command::new("sh");
        shell.arg("-c").arg("\"$@\" &").arg("sh").args(&argv);
        self.set_client_env(&mut shell);
        tracing::info!(?argv, "spawn on request");
        match shell.status() {
            Ok(_) => Reply::done(id),
            Err(err) => Reply::err(id, ErrorCode::Failed, err.to_string()),
        }
    }

    fn ipc_key(&mut self, client: u64, id: u64, keys: Vec<u32>) -> Reply {
        if let Err(reply) = self.ipc_need(client, id, Some(Scope::Input)) {
            return reply;
        }
        if self.prompting() {
            return Reply::err(id, ErrorCode::Failed, "a password prompt is open");
        }
        if keys.is_empty() || keys.len() > MAX_KEYS || keys.iter().any(|&k| k == 0 || k > 247) {
            return Reply::err(
                id,
                ErrorCode::BadArguments,
                "1 to 16 evdev key codes, 1 to 247",
            );
        }
        if let Err(reply) = self.ipc_spend(id, 1) {
            return reply;
        }
        let keyboard = self.keyboard.clone();
        let order = keys
            .iter()
            .map(|&k| (k, KeyState::Pressed))
            .chain(keys.iter().rev().map(|&k| (k, KeyState::Released)));
        for (key, state) in order {
            // Straight to the focused window: the compositor's own bindings
            // never see these, so they can neither quit nor lock.
            keyboard.input::<(), _>(
                self,
                Keycode::new(key + 8),
                state,
                SERIAL_COUNTER.next_serial(),
                InputTime::now(),
                |_, _, _| FilterResult::Forward,
            );
        }
        Reply::done(id)
    }
}
