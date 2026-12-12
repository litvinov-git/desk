//! A socket for tools and scripts, speaking `protocol`: queries, commands and
//! events. `docs/ipc.md` says what may be on it and why. This file is the
//! connections and their limits; `commands` is what requests do.

mod commands;
mod control;
mod grants;
mod outbox;
mod pointer;
mod prompt;
mod snapshot;
mod socket;
mod tools;

use std::{
    collections::{HashMap, HashSet},
    io::{self, Read},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use protocol::{ErrorCode, EventKind, Line, Lines, Reply, parse_request};
use smithay::reexports::calloop::{
    Interest, Mode as CalloopMode, PostAction, RegistrationToken,
    generic::Generic,
    timer::{TimeoutAction, Timer},
};

use self::{
    grants::{Grants, Pidfd},
    outbox::Outbox,
    snapshot::Snapshot,
};
use crate::{api, state::State};

/// Connections beyond this are closed at once.
const MAX_CLIENTS: usize = 32;
/// What may wait for a client that does not read. Past it the client is dropped.
const MAX_PENDING_OUTPUT: usize = 256 * 1024;
/// How long half a line may sit before the client is dropped.
const PARTIAL_LINE_TIMEOUT: Duration = Duration::from_secs(10);
/// Read from one client at most this much per wake up, so that one cannot keep
/// the compositor from everything else.
const READ_BUDGET: usize = 256 * 1024;

#[derive(Default)]
pub struct Ipc {
    /// Where it listens; `None` if it is off.
    path: Option<PathBuf>,
    clients: HashMap<u64, Client>,
    next_id: u64,
    /// The last picture sent to subscribers, kept while there are any.
    snapshot: Option<Snapshot>,
    /// Who may do more than the safe commands.
    grants: Grants,
    /// The tools started from the configuration.
    tools: Vec<std::process::Child>,
    /// The password prompt, while one is up.
    prompt: Option<prompt::Prompting>,
    /// When a prompt was last refused.
    prompt_refused: Option<Instant>,
    /// The injected drag under way.
    drag: Option<pointer::Drag>,
    /// How much injected input is still allowed.
    budget: pointer::Budget,
}

impl Ipc {
    /// For `COMPOSITOR_SOCKET` in what the compositor starts.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    fn has_subscribers(&self) -> bool {
        self.clients.values().any(|c| !c.events.is_empty())
    }
}

impl Drop for Ipc {
    fn drop(&mut self) {
        if let Some(path) = &self.path {
            let _ = std::fs::remove_file(path);
        }
    }
}

struct Client {
    /// For reading and writing; the event loop holds the other end of it.
    stream: UnixStream,
    token: RegistrationToken,
    lines: Lines,
    out: Outbox,
    /// The process that connected; `None` if the kernel would not say.
    peer: Option<Pidfd>,
    events: HashSet<EventKind>,
    /// Since when half a line has been waiting.
    partial_since: Option<Instant>,
}

impl Client {
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.out
            .push(bytes)
            .map_err(|_| io::Error::other("the client does not read what it is sent"))?;
        self.flush()
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut stream = &self.stream;
        self.out.flush(&mut stream)
    }
}

/// How serving a client ended up.
enum Served {
    Alive,
    /// Gone, with the event loop's handle on it unless that is already known.
    Gone(Option<RegistrationToken>),
}

impl State {
    /// Starts listening. Without a socket the compositor works as before.
    pub fn start_ipc(&mut self) {
        let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") else {
            tracing::warn!("no XDG_RUNTIME_DIR: the ipc socket is off");
            return;
        };
        let bound = match socket::bind(Path::new(&dir), &self.socket_name) {
            Ok(bound) => bound,
            Err(err) => {
                tracing::warn!(%err, "the ipc socket is off");
                return;
            }
        };
        let accepting = self.loop_handle.insert_source(
            Generic::new(bound.listener, Interest::READ, CalloopMode::Level),
            |_, listener, state| {
                state.ipc_accept(listener);
                Ok(PostAction::Continue)
            },
        );
        if let Err(err) = accepting {
            tracing::warn!(%err, "the ipc socket is off");
            let _ = std::fs::remove_file(&bound.path);
            return;
        }
        let tick = Duration::from_secs(1);
        let timer =
            self.loop_handle
                .insert_source(Timer::from_duration(tick), move |_, _, state| {
                    state.ipc_expire();
                    TimeoutAction::ToDuration(tick)
                });
        if let Err(err) = timer {
            tracing::warn!(%err, "half sent lines will not time out");
        }
        tracing::info!(path = %bound.path.display(), "ipc listening");
        self.ipc.path = Some(bound.path);
        self.ipc.grants = Grants::new();
        self.start_tools();
    }

    fn ipc_accept(&mut self, listener: &UnixListener) {
        loop {
            match listener.accept() {
                Ok((stream, _)) => self.ipc_add(stream),
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) => {
                    tracing::warn!(%err, "failed to accept an ipc client");
                    break;
                }
            }
        }
    }

    fn ipc_add(&mut self, stream: UnixStream) {
        match socket::peer_uid(&stream) {
            Ok(uid) if uid == socket::euid() => {}
            Ok(uid) => {
                tracing::warn!(uid, "refused an ipc client of another user");
                return;
            }
            Err(err) => {
                tracing::warn!(%err, "refused an ipc client without credentials");
                return;
            }
        }
        if self.ipc.clients.len() >= MAX_CLIENTS {
            tracing::warn!("refused an ipc client: too many");
            return;
        }
        let peer = Pidfd::peer(&stream).ok();
        let write = stream
            .set_nonblocking(true)
            .and_then(|()| stream.try_clone());
        let write = match write {
            Ok(write) => write,
            Err(err) => {
                tracing::warn!(%err, "failed to set up an ipc client");
                return;
            }
        };

        let id = self.ipc.next_id;
        self.ipc.next_id += 1;
        let registered = self.loop_handle.insert_source(
            // Edge triggered: every wake up reads until it would block.
            Generic::new(stream, Interest::BOTH, CalloopMode::Edge),
            move |_, _, state| {
                Ok(match state.ipc_serve(id) {
                    Served::Alive => PostAction::Continue,
                    Served::Gone(_) => PostAction::Remove,
                })
            },
        );
        match registered {
            Ok(token) => {
                self.ipc.clients.insert(
                    id,
                    Client {
                        stream: write,
                        token,
                        lines: Lines::default(),
                        out: Outbox::new(MAX_PENDING_OUTPUT),
                        peer,
                        events: HashSet::new(),
                        partial_since: None,
                    },
                );
            }
            Err(err) => tracing::warn!(%err, "failed to register an ipc client"),
        }
    }

    /// Reads what a client sent, answers it and sends what is waiting.
    fn ipc_serve(&mut self, id: u64) -> Served {
        let mut buffer = [0u8; 8192];
        let mut budget = READ_BUDGET;
        loop {
            let Some(client) = self.ipc.clients.get(&id) else {
                return Served::Gone(None);
            };
            let read = (&client.stream).read(&mut buffer);
            match read {
                Ok(0) => return Served::Gone(self.ipc_forget(id)),
                Ok(n) => {
                    if !self.ipc_input(id, &buffer[..n]) {
                        return Served::Gone(self.ipc_forget(id));
                    }
                    budget = budget.saturating_sub(n);
                    if budget == 0 {
                        // Edge triggered: nothing would wake us for the rest.
                        let again = self.loop_handle.insert_source(
                            Timer::immediate(),
                            move |_, _, state| {
                                if let Served::Gone(Some(token)) = state.ipc_serve(id) {
                                    state.loop_handle.remove(token);
                                }
                                TimeoutAction::Drop
                            },
                        );
                        if let Err(err) = again {
                            tracing::warn!(%err, "an ipc client may stall");
                        }
                        break;
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return Served::Gone(self.ipc_forget(id)),
            }
        }
        match self.ipc.clients.get_mut(&id).map(Client::flush) {
            Some(Ok(())) => Served::Alive,
            _ => Served::Gone(self.ipc_forget(id)),
        }
    }

    /// Handles bytes from a client. False if the client is to be dropped,
    /// which has already been taken care of except for the event loop's end.
    fn ipc_input(&mut self, id: u64, bytes: &[u8]) -> bool {
        let Some(client) = self.ipc.clients.get_mut(&id) else {
            return false;
        };
        let lines = client.lines.push(bytes);
        client.partial_since = if client.lines.is_partial() {
            client.partial_since.or_else(|| Some(Instant::now()))
        } else {
            None
        };
        for line in lines {
            let (reply, close) = match line {
                Line::TooLong => (Reply::err(0, ErrorCode::TooLong, "line too long"), true),
                Line::Complete(bytes) => match parse_request(&bytes) {
                    Ok(request) => match self.ipc_command(id, request) {
                        Some(reply) => (reply, false),
                        // Answered later, by the prompt.
                        None => continue,
                    },
                    Err(reply) => (reply, false),
                },
            };
            let sent = self
                .ipc
                .clients
                .get_mut(&id)
                .is_some_and(|client| client.send(&protocol::encode(&reply)).is_ok());
            if !sent || close {
                self.ipc_forget(id);
                return false;
            }
        }
        true
    }

    /// Takes a client out of the books. Its source in the event loop goes when
    /// that is told so, or is removed by whoever got the token back.
    fn ipc_forget(&mut self, id: u64) -> Option<RegistrationToken> {
        let client = self.ipc.clients.remove(&id)?;
        if self.ipc.clients.is_empty() {
            self.ipc.snapshot = None;
        }
        self.ipc_prompt_client_gone(id);
        self.ipc_drag_client_gone(id);
        Some(client.token)
    }

    fn ipc_drop(&mut self, id: u64) {
        if let Some(token) = self.ipc_forget(id) {
            self.loop_handle.remove(token);
        }
    }

    /// Sends a reply that was not ready when its request came.
    fn ipc_send(&mut self, id: u64, reply: &Reply) {
        let failed = self
            .ipc
            .clients
            .get_mut(&id)
            .is_some_and(|client| client.send(&protocol::encode(reply)).is_err());
        if failed {
            self.ipc_drop(id);
        }
    }

    /// Drops clients that left a line unfinished for too long.
    fn ipc_expire(&mut self) {
        self.ipc.grants.prune();
        self.reap_tools();
        self.ipc_prompt_expire();
        let stale: Vec<u64> = self
            .ipc
            .clients
            .iter()
            .filter(|(_, c)| {
                c.partial_since
                    .is_some_and(|since| since.elapsed() > PARTIAL_LINE_TIMEOUT)
            })
            .map(|(&id, _)| id)
            .collect();
        for id in stale {
            tracing::debug!(id, "dropped an ipc client with half a line");
            self.ipc_drop(id);
        }
    }

    /// Sends an event to whoever subscribed to its kind.
    fn ipc_broadcast(&mut self, event: &protocol::Event) {
        let kind = event.kind();
        let line = protocol::encode(event);
        let mut dead = Vec::new();
        for (&id, client) in &mut self.ipc.clients {
            if client.events.contains(&kind) && client.send(&line).is_err() {
                dead.push(id);
            }
        }
        for id in dead {
            tracing::debug!(id, "dropped an ipc client that does not keep up");
            self.ipc_drop(id);
        }
    }

    /// Passes on an event the configuration's hook is about to get.
    pub fn ipc_event(&mut self, event: &api::Event) {
        if self.ipc.has_subscribers() {
            self.ipc_broadcast(&commands::from_api(event));
        }
    }

    /// Tells subscribers what changed since the last batch of events.
    pub fn ipc_publish(&mut self) {
        if !self.ipc.has_subscribers() {
            self.ipc.snapshot = None;
            return;
        }
        let now = self.ipc_snapshot();
        if let Some(before) = self.ipc.snapshot.replace(now.clone()) {
            for event in snapshot::diff(&before, &now) {
                self.ipc_broadcast(&event);
            }
        }
    }
}
