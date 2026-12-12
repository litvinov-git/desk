# IPC between the compositor and its tools

The plan is a desktop made of small separate binaries (launcher, audio,
Bluetooth, network, file picker, the lock screen, `compositorctl`) that talk to
the compositor, which is the one authority on session state. Tools never talk to
each other.

## What exists

- `protocol/` is the wire format, with tests (`protocol/tests/wire.rs`). It has
  no sockets and does not know the compositor.
- `compositor/src/ipc/` is the socket side of it: the safe tier below, the
  grant tier (`grants.rs`, `control.rs`), startup tools (`tools.rs`). The
  client is `ctl/` (`cctl`). `docs/control.md` says what was built and decided.
  The password prompt is `prompt/` (`desk-prompt`). Not built: the indicator
  and revoke key.

### The protocol

- One JSON value per line. A request is `{"id":N,"cmd":…}`, its reply
  `{"id":N,"ok":…}` or `{"id":N,"err":{"code":…,"msg":…}}`. After `subscribe`
  the connection also receives events, `{"event":…}`, with no `id`.
- Unknown fields are ignored. Unknown commands and bad arguments get an error
  reply (`parse_request` returns it ready to send), never a panic.
- `Lines` cuts a byte stream into lines and drops any longer than `MAX_LINE`
  (64 KiB) without buffering it. `Lines::is_partial` is for timing out a client
  that stops halfway.
- `window-areas` lists where the shown windows are (monitor, `[x, y, w, h]`, which one is focused), bottom to top,
  with nothing that says what they are; for the screenshot tool. Titles and app ids of all windows need `inspect`.
- `hello` is optional; `VERSION` is bumped when an older client cannot ignore a
  change.
- Commands: `hello monitors workspaces focused window-areas locked run lock monitor-enable
  monitor-rotate subscribe grants`, and those that need a grant: `grant delegate
  revoke can windows focus-window close-window move-window spawn key`. Events: `monitor-added monitor-removed switch
  workspace layout focus lock`. These mirror `compositor/src/api.rs`.

### In the compositor

- `socket.rs` creates the socket (checks below), `outbox.rs` is a client's
  bounded output queue, `snapshot.rs` is the picture compared after each batch
  of events, `commands.rs` is what requests do, `mod.rs` is the connections.
  The first three are tested without a compositor; `compositor/tests/ipc_live.py`
  drives a nested one (see `docs/testing.md`).
- It starts from `main.rs` (`start_ipc`) and is simply off, with a warning, if
  the socket cannot be made safely.
- `COMPOSITOR_SOCKET` is set in everything the compositor starts, and removed
  when the compositor has no socket, so a nested instance's children never get
  the session's.
- `workspace`, `layout`, `focus` and `lock` events come from comparing snapshots
  after each batch, not from the places that change things. So a change that
  undoes itself within one batch is not announced, and only the end result is.
  Subscribing takes the first snapshot at once. `monitor-added`,
  `monitor-removed` and `switch` are the configuration's own events, passed on
  as they are queued.
- `run` is refused while the session is locked, as keys are. Queries are not.
  `focused` is `null` without a window; the `focus` event then has
  `app_id: null` and the workspace that is current.
- `run` with `show` starts that workspace's application, as its key does.

## What must never be in the protocol

Anything on the socket is reachable by every process of the user's, so none of
these exist in the safe tier (spawning and keys exist only behind a grant, see
`docs/control.md`), and `there_is_no_way_to_spawn_or_quit` tests the rest: unlock or anything
touching passwords, spawning arbitrary commands, quitting, capturing the
screen, injecting keys or pointer input, changing the configuration. `run` takes
named actions only (workspaces by name), never `Spawn` or `Custom`. Tools start
apps themselves. Adding any of these is an explicit decision.

## Security design (agreed, not built)

The trust boundary is the user's uid. Nothing local stops a hostile process of
the same user outright; the goal is to keep out other users and sandboxes, to
make the worst a same-user process can do harmless, and to stop impersonation of
the desktop's own tools. niri and Hyprland both treat their socket as fully
trusted and leave sandboxing to the user.

Two tiers of connection (the first is built; the second was redesigned, see
`docs/control.md`):

1. **The socket**, `$XDG_RUNTIME_DIR/compositor-$WAYLAND_DISPLAY.sock` (named
   after the Wayland socket so the nested `--winit` instance never replaces the
   real session's). For scripts and `cctl`. Mode 0600 (`umask 0177`),
   after checking that the runtime directory is the user's and 0700. Never
   `/tmp`, never an abstract socket (those ignore file permissions). On accept,
   check `SO_PEERCRED` for the same uid. A stale socket is removed only if
   connecting to it is refused. Limits: line length, client count (about 32), a
   cap on each subscriber's queued output (a slow subscriber is dropped, never
   buffered without bound), a timeout on half sent lines. It accepts the safe
   commands only: queries, `subscribe`, and `run` for named actions.
2. **A grant** (superseded design: an inherited `socketpair` descriptor,
   `COMPOSITOR_FD=3`). A process gets more than the safe commands only through
   a grant held by the compositor, keyed by the process's pidfd: given at
   startup to tools the compositor spawns, or at runtime after a password
   prompt drawn by the compositor, and passed on only by explicit delegation.
   An inherited descriptor cannot be revoked, cannot expire and does not
   extend to children. The full design is in `docs/control.md`. It still depends
   on `kernel.yama.ptrace_scope = 1` (the Arch default, checked).

Considered and not chosen: a group or a separate user for tools (a group alone
cannot tell processes of the same uid apart; a separate user cannot read the
user's files or start their apps), setgid binaries (a large GUI stack running
with elevated privilege in an environment the attacker controls), an
allow list of peer executables, and checksums of tool binaries (the expected
hash needs a trusted home, a check-then-run gap, and the threat already needs
root).

Spawning tools: absolute paths fixed at build time, never looked up in `PATH`.
Before each spawn check that the path is a regular file owned by root, not group
or world writable, with every parent directory the same, and run the file that
was checked (`fexecve`). A dev setting, off in release builds, may relax this
for `target/`.

## Next steps

1. The grant indicator and revoke key (`docs/control.md`), then a real
   `screenshot` command. The password prompt is built.
2. The launcher as the first real client; then split the lock screen into its
   own client over `ext-session-lock-v1` (the compositor already speaks it), and
   a shared `ui` crate once two clients need the same egui and fastframe
   glue. The split is done (`lock/`); the built in lock is gone, so
   the separate one must be installed (`just lock::install`) and tried on the real session.
