//! The password prompt for a runtime grant. The compositor decides and holds the
//! keyboard; a helper it starts (`desk-prompt`, `../prompt/`) draws and checks
//! the password, over a connection only the two of them have. Its surface is
//! shown alone on its monitor, and only its `granted` gives the grant: a crash,
//! a kill or silence is a no.

use std::{
    io::{self, Read},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::{net::UnixStream, process::CommandExt},
    },
    path::Path,
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use protocol::{ErrorCode, PROMPT_GRANTED, PromptProcess, PromptRequest, Reply, Scope};
use smithay::{
    desktop::{LayerSurface, layer_map_for_output},
    input::keyboard::KeyboardHandle,
    reexports::{
        calloop::{Interest, Mode as CalloopMode, PostAction, RegistrationToken, generic::Generic},
        wayland_server::{
            Resource,
            backend::{ClientId, DisconnectReason},
            protocol::wl_surface::WlSurface,
        },
    },
    utils::SERIAL_COUNTER,
};

use super::{
    grants::{self, NewGrant, Pidfd},
    tools::{open_checked, trusted_owners},
};
use crate::{
    state::{ClientState, State},
    wm::is_mapped,
};

/// An unanswered prompt goes away.
const TIMEOUT: Duration = Duration::from_secs(120);
/// After a refusal, so that no process can keep the screen covered in prompts.
const COOLDOWN: Duration = Duration::from_secs(3);
/// What of the environment the helper gets: enough for the fonts and the
/// language, and nothing that changes what it loads or where it connects.
const ENVIRONMENT: [&str; 7] = [
    "HOME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "XDG_RUNTIME_DIR",
    "XDG_DATA_DIRS",
    "DBUS_SESSION_BUS_ADDRESS",
];
/// Arguments kept of a process's command line.
const MAX_SHOWN_ARGS: usize = 64;

/// The grant a request asks for, waiting for the user.
pub(super) struct Wanted {
    pub target: Pidfd,
    pub scopes: Vec<Scope>,
    pub ttl: Option<u64>,
    pub descendants: bool,
}

/// The prompt that is up.
pub(super) struct Prompting {
    /// The connection and request to answer.
    client: u64,
    request: u64,
    wanted: Wanted,
    helper: Child,
    /// The helper's Wayland connection; its surface is the prompt.
    wayland: ClientId,
    /// Watches for the answer, until the event loop drops it itself.
    answer: Option<RegistrationToken>,
    said: Vec<u8>,
    since: Instant,
}

impl State {
    pub fn prompting(&self) -> bool {
        self.ipc.prompt.is_some()
    }

    /// The prompt's surface and the monitor it is on, once it has something to show.
    pub fn prompt_surface(&self) -> Option<(usize, LayerSurface)> {
        let wayland = &self.ipc.prompt.as_ref()?.wayland;
        let is_prompt = |surface: &WlSurface| {
            surface.client().is_some_and(|c| c.id() == *wayland) && is_mapped(surface)
        };
        self.outputs
            .iter()
            .enumerate()
            .find_map(|(monitor, output)| {
                let map = layer_map_for_output(output);
                let layer = map.layers().find(|l| is_prompt(l.wl_surface()))?;
                Some((monitor, layer.clone()))
            })
    }

    /// Puts up the prompt; the reply to `request` comes when it is answered.
    pub(super) fn ipc_prompt(
        &mut self,
        client: u64,
        request: u64,
        wanted: Wanted,
        command: Vec<String>,
    ) -> Result<(), Reply> {
        let fail = |msg: &str| Reply::err(request, ErrorCode::Failed, msg);
        if self.prompting() {
            return Err(fail("another prompt is open"));
        }
        if self
            .ipc
            .prompt_refused
            .is_some_and(|at| at.elapsed() < COOLDOWN)
        {
            return Err(fail("a prompt was just refused; try again in a moment"));
        }
        let asker = self.ipc_peer(client).map(describe);
        let (Some(Ok(asker)), Ok(subject)) = (asker, describe(&wanted.target)) else {
            return Err(fail("cannot tell which processes these are"));
        };
        let shown = PromptRequest {
            asker,
            subject,
            command,
            scopes: wanted.scopes.clone(),
            ttl: wanted.ttl,
            descendants: wanted.descendants,
        };
        match self.start_prompt(&shown) {
            Ok((helper, wayland, answer)) => {
                self.ipc.prompt = Some(Prompting {
                    client,
                    request,
                    wanted,
                    helper,
                    wayland,
                    answer: Some(answer),
                    said: Vec::new(),
                    since: Instant::now(),
                });
                self.take_input_for_prompt();
                Ok(())
            }
            Err(err) => {
                tracing::error!(%err, "cannot start the grant prompt");
                Err(fail("the password prompt cannot be started"))
            }
        }
    }

    fn start_prompt(
        &mut self,
        request: &PromptRequest,
    ) -> io::Result<(Child, ClientId, RegistrationToken)> {
        let (ours, theirs) = UnixStream::pair()?;
        // A socket, not a pipe: it cannot be opened again through `/proc`.
        let (answer, verdict) = UnixStream::pair()?;
        answer.set_nonblocking(true)?;

        // The nested compositor of a debug build may be given a stand-in.
        let stand_in = self
            .dev_env("COMPOSITOR_DEV_PROMPT")
            .map(|path| (Command::new(path), None));
        let (mut helper, _file) = match stand_in {
            Some(stand_in) => stand_in,
            None => {
                let path = self.config.prompt_command;
                let file = open_checked(Path::new(path), &trusted_owners())?;
                let mut command = Command::new(format!("/proc/self/fd/{}", file.as_raw_fd()));
                command.arg0(path);
                (command, Some(file))
            }
        };
        let json = String::from_utf8_lossy(&protocol::encode(request))
            .trim_end()
            .to_string();
        let socket = theirs.as_raw_fd();
        helper
            .arg(json)
            .env_clear()
            .envs(
                ENVIRONMENT
                    .iter()
                    .filter_map(|&name| Some((name, std::env::var_os(name)?))),
            )
            .env("WAYLAND_SOCKET", socket.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::from(OwnedFd::from(verdict)));
        // Safety: only `fcntl`, which is safe after a fork.
        unsafe {
            helper.pre_exec(move || match libc::fcntl(socket, libc::F_SETFD, 0) {
                -1 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            });
        }
        let wayland = self
            .display_handle
            .insert_client(ours, Arc::new(ClientState::default()))?
            .id();
        let spawned = helper.spawn().and_then(|child| {
            let token = self
                .loop_handle
                .insert_source(
                    Generic::new(answer, Interest::READ, CalloopMode::Level),
                    |_, answer, state| Ok(state.ipc_prompt_read(answer)),
                )
                .map_err(|err| io::Error::other(err.to_string()));
            match token {
                Ok(token) => Ok((child, token)),
                Err(err) => {
                    let mut child = child;
                    let _ = child.kill();
                    let _ = child.wait();
                    Err(err)
                }
            }
        });
        match spawned {
            Ok((child, token)) => Ok((child, wayland, token)),
            Err(err) => {
                self.drop_wayland_client(wayland);
                Err(err)
            }
        }
    }

    /// Ends whatever held the keyboard or pointer, so that the next key goes to
    /// the prompt or nowhere.
    fn take_input_for_prompt(&mut self) {
        self.end_popup_grab();
        self.release_for_lock();
        let pointer = self.pointer.clone();
        pointer.unset_grab(
            self,
            SERIAL_COUNTER.next_serial(),
            smithay::backend::input::InputTime::now(),
        );
        let keyboard: KeyboardHandle<State> = self.keyboard.clone();
        keyboard.unset_grab(self);
        self.refresh_focus();
        self.needs_redraw = true;
    }

    /// Reads what the helper says; the line that grants, or the end of it.
    fn ipc_prompt_read(&mut self, mut answer: &UnixStream) -> PostAction {
        let mut buffer = [0u8; 64];
        let read = answer.read(&mut buffer);
        let Some(prompt) = &mut self.ipc.prompt else {
            return PostAction::Remove;
        };
        let granted = match read {
            Ok(0) => false,
            Ok(n) => {
                prompt.said.extend_from_slice(&buffer[..n]);
                match prompt.said.iter().position(|&b| b == b'\n') {
                    Some(end) => &prompt.said[..end] == PROMPT_GRANTED.as_bytes(),
                    None if prompt.said.len() < buffer.len() => return PostAction::Continue,
                    None => false,
                }
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => return PostAction::Continue,
            Err(_) => false,
        };
        // The event loop drops this source, as told below.
        prompt.answer = None;
        self.ipc_prompt_end(if granted {
            Ok(())
        } else {
            Err("refused at the prompt")
        });
        PostAction::Remove
    }

    /// Takes the prompt down and answers its request; a grant only for `Ok`.
    fn ipc_prompt_end(&mut self, verdict: Result<(), &str>) {
        let Some(mut prompt) = self.ipc.prompt.take() else {
            return;
        };
        if let Some(token) = prompt.answer.take() {
            self.loop_handle.remove(token);
        }
        let _ = prompt.helper.kill();
        let _ = prompt.helper.wait();
        self.drop_wayland_client(prompt.wayland);

        let id = prompt.request;
        let wanted = prompt.wanted;
        let reply = match verdict {
            Ok(()) if self.lock.is_locked() => {
                Reply::err(id, ErrorCode::Failed, "the session is locked")
            }
            Ok(()) if !wanted.target.alive() => {
                Reply::err(id, ErrorCode::NotFound, "the process has exited")
            }
            Ok(()) => self.ipc_add_grant(id, wanted),
            Err(why) => {
                self.ipc.prompt_refused = Some(Instant::now());
                Reply::err(id, ErrorCode::Denied, why)
            }
        };
        self.ipc_send(prompt.client, &reply);
        self.refresh_focus();
        self.needs_redraw = true;
    }

    fn drop_wayland_client(&mut self, client: ClientId) {
        self.display_handle
            .backend_handle()
            .kill_client(client, DisconnectReason::ConnectionClosed);
    }

    pub(super) fn ipc_add_grant(&mut self, id: u64, wanted: Wanted) -> Reply {
        let added = self.ipc.grants.add(NewGrant {
            parent: None,
            pidfd: wanted.target,
            scopes: wanted.scopes,
            descendants: wanted.descendants,
            expires: grants::expiry(wanted.ttl),
            startup: false,
        });
        match added {
            Ok(grant) => Reply::ok(id, &grant),
            Err(err) => Reply::err(id, ErrorCode::Failed, err.to_string()),
        }
    }

    /// Takes the prompt down unanswered, as a refusal.
    pub fn cancel_prompt(&mut self, why: &str) {
        self.ipc_prompt_end(Err(why));
    }

    /// The connection is gone, and with it whoever would have got the answer.
    pub(super) fn ipc_prompt_client_gone(&mut self, client: u64) {
        if self.ipc.prompt.as_ref().is_some_and(|p| p.client == client) {
            self.cancel_prompt("the requester left");
        }
    }

    pub(super) fn ipc_prompt_expire(&mut self) {
        let Some(prompt) = &self.ipc.prompt else {
            return;
        };
        if !prompt.wanted.target.alive() {
            self.cancel_prompt("the process has exited");
        } else if prompt.since.elapsed() > TIMEOUT {
            self.cancel_prompt("the prompt was not answered");
        }
    }
}

/// What the kernel says a process is, and what it says its arguments are.
fn describe(process: &Pidfd) -> io::Result<PromptProcess> {
    let pid = process.pid()?;
    let exe = std::fs::read_link(format!("/proc/{pid}/exe"))?;
    let cmdline = std::fs::read(format!("/proc/{pid}/cmdline"))?;
    // Read by number: still the same process only if it has not exited.
    if !process.alive() {
        return Err(io::Error::other("the process has exited"));
    }
    let args = cmdline
        .split(|&b| b == 0)
        .filter(|a| !a.is_empty())
        .take(MAX_SHOWN_ARGS)
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    Ok(PromptProcess {
        pid,
        exe: exe.to_string_lossy().into_owned(),
        args,
    })
}
