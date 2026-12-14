# Grants and desktop control

Status: built except the indicator and the revoke key (see
"What was built" at the end); where the text below says "not built" read that
section. Written at the end of a long design discussion so that a new session
can pick it up. `docs/ipc.md` has the socket
and protocol this builds on (that part exists); this file is about letting some
processes do more than the safe commands, in particular letting Claude drive and
test the desktop, with the user's authorization.

## Goal

Some tools (the launcher, a screenshot tool, Claude for desktop control and
testing) need commands that must not be open to every process of the user:
screenshots, key and pointer input, window control, spawning. They get them only
through a **grant**: a record in the compositor saying that one process (and
optionally what it starts) may use named scopes for a limited time. The user
authorizes the first grant with a password prompt drawn by the compositor.

## Threat model

- The uid boundary does not separate Claude from the user's other processes, and
  neither does a keyring: any process of the user can ask an unlocked keyring.
  So a stored token or a keyring adds convenience, not security. Nothing is
  stored.
- What holds is the compositor drawing the prompt itself (like the lock screen),
  so no client can fake it or answer it, and identity taken from the kernel, not
  from anything a process says about itself.
- The aim is the same as in `docs/ipc.md`: stop accidents, impersonation and
  other users, and keep the worst a same-user process can do small and visible.
  A process the user has granted, or one it is tricked into running (a hostile
  file or prompt for Claude), acts with that grant; scopes, TTL, the indicator
  and the kill key limit that.

## Decisions

1. **Grants live only in compositor memory.** They never survive a compositor
   restart or a reboot. Anything that must have access after a restart is
   either started by the compositor (a startup grant, from `config.rs`) or runs
   as root.
2. **Two ways to get a grant.** (a) *Startup*: the compositor spawns the tool
   itself, keeps its pidfd and adds a table entry from the config; no prompt.
   (b) *Runtime*: a request on the socket shows the compositor's password prompt.
   This replaces the "inherited `socketpair` fd" tier written in `docs/ipc.md`:
   the fd cannot be revoked, cannot expire and does not extend to children.
3. **Identity is a pidfd, compared exactly.** The key of a grant is the 64 bit
   inode number of the process's pidfd (`fstat(pidfd).st_ino`); the compositor
   also holds the pidfd. Never key on a pid number or a pidfd's fd number. See
   "Identity" below for what was verified.
4. **Nothing is inherited automatically.** Authority passes to another process
   only by an explicit request from a process that already holds it
   (*delegation*). This keeps who-has-access traceable and means a process
   cannot get access by placing itself under a privileged parent.
5. **Delegation is auto-approved, with checks, and logged.** No prompt for it.
   The compositor checks: the scopes are a subset of the requester's, the target
   is a descendant of the requester, the expiry is no later than the
   requester's. The requester names the child by passing a pidfd over the socket
   (`SCM_RIGHTS`). Grants form a recorded tree; revoking a node revokes
   everything below it.
6. **A delegation may carry `descendants`**: the child and everything it starts
   later. It is opt-in, never implicit, and the password prompt says so in
   words. It exists because Claude Code starts a fresh shell for every command
   (checked: each Bash call is a new `zsh` in its own session), so there is no
   long lived shell to hold a grant, and Claude's shells cannot delegate by
   themselves. The hop where control leaves programs we write needs this flag.
   Launchers and terminals never get it.
7. **The compositor owns the password prompt; a helper it starts draws it.**
   The compositor decides when it is up, gives it the keyboard, shows it alone
   on its monitor and takes the answer. The helper, `desk-prompt` (`prompt/`),
   draws it and checks the password with PAM (`authkit/`, shared with the lock
   screen). It is not an ordinary client, which could be overlaid or imitated:
   - started from a fixed absolute path, to a file only root can change, never
     looked up in `PATH`, with a cleared environment;
   - connected over a socket pair of its own (`WAYLAND_SOCKET`), so the
     compositor knows its surface and no other client can pose as it;
   - it answers `granted` on a second socket pair (its standard output). A
     pipe would not do: another process of the user could reopen it through
     `/proc/<pid>/fd` and write to it. It also turns off dumpability;
   - anything else (exit, crash, Escape, three wrong passwords, 120 s without
     an answer, a lock, the requester or the target going away, the monitor
     going away) is a refusal.

   While it is up, keys go to it or nowhere (from the moment it is asked for, so
   nothing typed lands in a window), the pointer reaches nothing else, only
   media keys, locking and VT switching work, `key` requests and popup grabs
   are refused. One prompt at a time, and 3 s of pause after a refusal. It
   ignores keys for its first half second.

   It shows: the requester's program path and process number, what the
   requester says it will run, the target (when it is not just the requester's
   own child about to run that), the access in words, and the duration. Paths
   and pids come from the kernel; **the command line is the requester's claim**
   and is labelled so, because with `allow` the command has not started when the
   prompt is up. Everything a process says about itself is escaped, and a cut
   value says how much is left out.

   Drawing it inside the compositor was the earlier decision. The helper keeps
   egui, fonts and PAM out of the compositor, and its crash refuses a grant
   instead of ending the session. Not solved by either: a program drawing a
   convincing fake prompt to collect the password.
   Also open: the helper draws with the desktop's fonts, which the user's own
   processes can change, so one of them could make the text mislead. Drawing
   with a bundled font only would close that.
8. **Visible and revocable.** An on-screen indicator while any grant is live;
   a keybind that revokes all grants, read from physical devices only; every
   grant and delegation logged; a grant ends at its TTL if one was set, when its process
   exits (its pidfd shows it dead), or on revoke.
9. **Never granted, in any ring:** unlocking the session, quitting, changing
   the configuration. All control commands are refused while the session is
   locked (as `run` already is); queries stay open.
10. **A kernel floor.** The control tier needs `PIDFD_GET_INFO` with `ppid` and
    `SO_PEERPIDFD`. Check the returned `mask` and refuse to enable the tier if
    a field is missing. This machine (7.3.8) has them. 64 bit only.

## Identity

Verified on this machine:

- `fstat(pidfd).st_ino` is the same for two pidfds of one process, differs for
  another process, and a dead process's pidfd keeps its number.
- With a forced pid reuse (a fresh pid namespace via `unshare -Upfr`, writing
  `/proc/sys/kernel/ns_last_pid`) the same pid number came back with a different
  inode number.
- The inode number is a per struct pid counter, unique for a boot on 64 bit
  kernels (kernel pull request for 6.9, `fs/pidfs.c`). I found no kernel
  statement of "never reused" in those words, and the wrap (2^64) was not
  tested. Pair it with `/proc/sys/kernel/random/boot_id` if an id is ever
  logged. It is an identifier, not a credential.

Ancestry without `/proc` parsing: `PIDFD_GET_INFO` returns `pid`, `ppid`, uids,
cgroup id and exit status atomically for a pidfd. To walk up: read the child's
`ppid` (Q), `pidfd_open(Q)`, then read the child's `ppid` again and require it
still to be Q. If Q had died and its number been reused in between, the child
would already have been reparented. This is my reasoning, not yet tested; test
it with the forced reuse namespace above. Fail closed on any mismatch.

Where numbers still enter, and the guard:

- the walk above (double read);
- `cctl grant <name>`: find the ancestor by the basename of its real executable
  (`/proc/<pid>/exe`), never by its name (a process sets that freely), take the
  nearest, and show its path and pid in the prompt; `pid N` is the exact form;
- a peer in another pid namespace (Flatpak, `unshare`) may have a translated or
  missing pid: no pidfd, no privileges;
- privileged commands re-check the peer on every command, not only on connect.

Why not other identities, so nobody retries them:

- *Session id* (the `sudo` timestamp idea): Claude Code runs each command in a
  new session, so it never matches the next call.
- *cgroups*: a process of the same uid can move itself between cgroups it can
  write, so membership is forgeable.
- *An inherited fd or a token*: cannot be revoked or tied to a process, and a
  token is readable by anything of the user.

Can a process place itself under a privileged parent? No. The parent is set by
the kernel at fork and changes only when the parent dies (to a subreaper
ancestor or init). Outsiders cannot be reparented into the tree, cannot ptrace
it (`ptrace_scope = 1`, which this depends on, as in `docs/ipc.md`), and a
process that daemonizes leaves the tree, which fails in the safe direction.
Handing a connected socket to another process is the holder giving away its key.

## Scopes and rings

Scopes: `inspect` (window list with titles and geometry), `capture`
(screenshots), `input` (keys, typing, pointer), `windows` (focus, close,
move), `spawn` (launch programs; Claude already has a shell, so this adds
little, but say so in the prompt).

Rings are named bundles, fixed in the code:

| Ring | Scopes |
|---|---|
| `observe` | `inspect` |
| `interact` | `inspect`, `windows`, `input` |
| `control` | everything above |

(The exact bundles were proposed and not objected to; confirm before building.)
Default duration: **indefinite** (decided by the user), configurable in
`config.rs`. An indefinite grant still ends when its process exits, on revoke,
or when the compositor restarts; a duration keyword (`30m`) on the command
overrides the default for that grant. The prompt says "until it exits" when
there is no limit.

## Protocol additions

Safe tier (no grant): `grants` (the tree of live grants).

Needs a grant: `grant {ring|scopes, ttl, for}` (runtime request, shows the
prompt), `delegate {pidfd, scopes, ttl, descendants}`, `revoke`, `windows` (id,
app_id, title, workspace, geometry, focus), `screenshot {output|window|region}`
(the reply passes a memfd with `SCM_RIGHTS`; a 4K PNG does not fit the 64 KiB
line limit), `key`, `type`, `pointer-move`, `click`, `scroll` (through Smithay's
normal input path as a virtual device, rate limited, refused while the prompt or
the lock screen is up), `focus`, `close`, `move-to` by window id, `spawn
{argv}`, `wait-event` (on top of `subscribe`).

Keep `docs/ipc.md`'s list of what must never be in the protocol in mind: unlock,
quit and configuration changes stay out even under a grant.

## `cctl`

The client is renamed from `compositorctl` to **`cctl`**: `compctl` is a zsh
builtin (checked), and it would win over any binary in `$PATH`, including for
Claude, whose shell is zsh. Output is text by default and `--json` for Claude.

Grammar (plain words, no flags for the grant verbs):

    cctl allow <ring> [keywords…]: <command> [args…]
    cctl grant <ring> [keywords…] <name | pid N>
    cctl grants
    cctl revoke [all]

- `allow` starts the command under the ring: `cctl` forks it, stopped, asks for
  the grant for that child (with `descendants`; keyword `alone` turns that
  off), and lets it run once the prompt is answered with the password.
- The first `cctl` word that **ends in `:`** closes the keywords; everything
  after it is the command and its arguments, passed on untouched (a program
  named `alone`, or an argument starting with `-`, is fine). The colon is
  attached to the last keyword (`control:`, `30m:`); a lone `:` is an error
  with a hint. A missing colon, or the colon on the program name, is an error
  and starts nothing. Keywords: rings, `alone`, a duration (`30m`, `2h`, `45s`;
  not `1:30`), `pid`. An unknown keyword is an error.
- `grant` attaches to an already running ancestor (see the identity section for
  matching). It has no command, so no colon.
- `cctl` never uses `sh -c`: the command is an argument list. It looks the
  command up in the user's `PATH`, opens the file it found, runs that open file
  (`fexecve`; a script by its path), and sends the resolved path and arguments
  for the prompt to show as its claim. Aliases and functions do not exist outside the
  shell: wrap them, e.g. `alias claude='cctl allow control: claude'`. `cctl
  allow control claude` (no colon) is an error.
- Tested in zsh and bash: a word ending in `:` (also `$ring:`, `"$ring":`)
  reaches the program unchanged. zsh only starts a modifier when a letter
  follows the colon. fish, nushell and dash were not installed, so untested.

## Claude

Start it through the wrapper: `cctl allow control: claude`. The skill
(`.claude/skills/desktop/SKILL.md`, written) tells
Claude the commands, `--json`, how to read a refusal, to check `cctl grants`,
and to ask the user to approve a prompt, never to work around one. The skill
only guides; the grant is what authorizes.
For tests of the compositor itself, a debug-build-only flag may allow control on
the nested `--winit` instance without a prompt (it must not exist in release
builds; see "Care" in `CLAUDE.md`).

## Build order

1. The grant table: pidfd keys, the ancestry walk, expiry, revoke; with the
   forced pid reuse test (`unshare -Upfr`, `ns_last_pid`).
2. `grant`, `delegate`, `grants`, `revoke` in `protocol/` and the compositor;
   the `cctl` crate (rename of the planned `compositorctl`), including `allow`
   and the grammar above with its tests.
3. The password prompt (built: `prompt/`, `authkit/`), the indicator and the
   revoke keybind.
4. The commands, in this order: `windows`, `screenshot`, input, window control,
   `spawn`.
5. The skill.

## Open questions

- The ring contents (above) are a proposal.
- Whether a plain physical confirm should be allowed for short grants. For now:
  always the password, as the user asked.
- The ancestry double read is argued, not tested. Which kernel added `ppid` to
  `pidfd_info` was not looked up (7.3.8 has it).
- `fexecve` of a script whose descriptor is close-on-exec can fail because the
  interpreter cannot open it; fall back to running the checked absolute path.
- How Claude Code behaves when started through the wrapper was not tried.

## What was built, and the choices made where this file was open

Code: `protocol/src/grant.rs` (scopes, rings, shapes), `compositor/src/ipc/`
`grants.rs` (table, pidfd identity, ancestry walk), `control.rs` (the commands),
`tools.rs` (startup tools); the client is `ctl/` (package and binary `cctl`).
Tests: unit tests in those files, `protocol/tests/wire.rs`, and
`compositor/tests/ipc_grants.py` against a nested compositor (`docs/testing.md`).

- **Rings** are as in the table; `control` is every scope. Default duration is
  indefinite (a constant, not yet in `config.rs`).
- **The password prompt** is `prompt/` (`desk-prompt`, installed to
  `/usr/bin` by the compositor's package; `prompt_command` in `config.rs`) and
  `compositor/src/ipc/prompt.rs`. The `grant` request stays unanswered until the
  prompt ends. What it says to the helper is `protocol::PromptRequest`. Its look
  is `deskkit/ui/src/grant.rs`. Only a *debug* build of a *nested* (`--winit`)
  compositor has test switches: `COMPOSITOR_DEV_GRANTS=1` approves without
  asking, `COMPOSITOR_DEV_PROMPT=path` runs a stand-in helper.
- **`grant {scopes, ttl, pid, descendants, command}`** is what `allow` and `grant` send
  (`command` is for the prompt only, empty for `grant`).
  The target is the requester, a process it started, or one that started it
  (checked with the pidfd ancestry walk, fail closed); never pid 1, the
  compositor, or another user's process. `allow` makes `cctl` fork the command
  stopped on a pipe, ask for the grant for the child's pid (valid because the
  child is not yet reaped), and release the child only on success.
- **`delegate` takes a pid, not a pidfd over `SCM_RIGHTS`.** Simpler, and safe
  because the target must be a strict descendant of the requesting process
  (walk from the target up, double read of the parent), so a reused pid can
  only be another descendant of the requester's own, whose authority it was
  delegating anyway. Scopes must be a subset, expiry no later than the parent's.
- **`revoke` is open to every connection** (a deviation: the spec lists it as
  needing a grant). It can only remove power, and the user, whose terminal
  holds no grant, must be able to do it. Without a `grant` it ends the
  caller's own grant; `revoke all` over the socket does not exist. The
  physical revoke key and the indicator are not built.
- **Grants end** at their time, when the process exits (checked each second and
  on each lookup), or on revoke, with everything made from them. A second
  grant for a process replaces the first.
- **Identity is looked up on every command**, from the connection's
  `SO_PEERPIDFD`, taken at accept. A grant with `descendants` covers a process
  whose ancestry reaches the grant's process; the nearest grant wins. A
  connected socket handed to another process is the holder giving away its key.
- **Kernel floor:** at start `kernel_floor` checks `pidfd_open`, `PIDFD_GET_INFO`
  (the parent number must match `getppid`) and `SO_PEERPIDFD`; if one fails
  grants are off and everything privileged is denied.
- **Commands built:** `grants` (safe tier), `grant`, `delegate`, `revoke`, `can`,
  `windows` (inspect), `focus-window`, `close-window`, `move-window` (windows),
  `spawn` (spawn; argv, never a shell line), `key`, `pointer-move`, `click`,
  `scroll`, `drag` (input). All are refused
  while the session is locked, except `grants` and `revoke`.
- **`key` goes to the focused window only**, with evdev codes, and never
  through the compositor's bindings, so injected keys cannot quit or lock.
  It is refused while the prompt is up. `cctl type` assumes a US layout.
- **Pointer** (`compositor/src/ipc/pointer.rs`): events go to clients the way a
  mouse's do (focus follows, a press focuses, popup menus work) but skip the
  compositor's button bindings, so Super + right button does nothing special.
  Coordinates are global, or relative to a window's content (`window`), where
  the point must be on that window and uncovered.
  All are refused while locked, while the prompt is up, while the user holds a
  mouse button, while a program has locked or confined the pointer, and while a
  drag runs. `drag` is paced (8 px every 8 ms, at most 4000 steps) because
  toolkits merge motion that arrives at once, and its reply comes when the
  button is up. Any physical key press, motion, button or wheel, a lock, a
  prompt, the grant ending, the window leaving the screen or the requester
  disconnecting stops it and releases the button.
- **Rate limit:** one token bucket over all injected input, 2000 requests at
  once and 200 more each second; a click costs its count, a drag one.
- **`screenshot` is not a compositor command.** `cctl screenshot` asks `can
  capture` and then runs `desk-screenshot screen` (no clipboard, no
  notification). The scope is therefore checked, not enforced: any process can
  run `desk-screenshot`. A real capture command (memfd over `SCM_RIGHTS`) is still to do.
- **Startup grants:** `Config::tools` (`settings::Tool`: absolute path, args,
  scopes, fallback) is started once X11 is up. The path is canonicalized, every
  directory above it and the file must be owned by root and not group or world
  writable (a debug build also accepts the user's own, for `target/`), and the
  opened file is what runs (`/proc/self/fd/N`; binaries only). Each tool's pidfd
  holds its grant, without descendants, with just the scopes listed (not a
  ring). A tool that dies is started again (checked each second; not after exit
  0, and given up after five runs in a row under ten seconds). One that cannot
  be started so has its `fallback` shell command run instead, with no grant.
  A debug build of a nested compositor takes the tools from
  `COMPOSITOR_DEV_TOOL_DIR`, by file name.
- **The hub's grant** (`inspect`, `windows`), for its window list: `hub/docs/windows-pictures.md`
  has why this and what it trusts.
- **`cctl allow`** runs scripts by their checked path (the interpreter must
  open them), other programs from the file it opened. It ignores SIGINT while
  waiting so that the child's exit code is passed on.
- The window id is a counter kept on the window, stable for its life.
  `focus-window` and `move-window` show the window's workspace first, which
  moves what the user sees.
