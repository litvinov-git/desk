# Notes: groups, portals, TCC and the grant design

Thinking notes from 2026-12-17, not a design. `docs/control.md` and `docs/ipc.md` are the design and are
what is built; this file records what was compared with it and what might be taken over. Facts about other systems
are from memory, not re-checked against their sources.

## Unix groups, exactly

- A group is a number (GID) and a name. The kernel has no group object and no membership table. A process carries
  credentials: real, effective, saved and fs UID; the same four GIDs; and a supplementary list (up to 65536).
- `/etc/passwd` gives the primary GID, `/etc/group` the members (`name:x:gid:m1,m2`), through NSS. Membership is applied
  once, at login (`initgroups` then `setgroups`, `setgid`, `setuid`, by login, sshd, su, sudo, the display manager) and
  inherited by `fork` and `exec`. Editing `/etc/group` does not touch running processes. Adding groups needs
  `CAP_SETGID`; dropping them does not.
- File check: owner match uses only the owner bits and stops; else a group match (fsgid or supplementary) uses the
  group bits; else other. ACLs add named entries. A file `0007` denies its group and allows everyone else.
- Related: setgid executables (egid becomes the file's group), setgid directories (new files inherit the group),
  `SupplementaryGroups=` in systemd, `%group` in sudoers, device groups (`input`, `video`), logind's per-seat ACLs.
- Unix sockets: connecting needs write permission on the socket file, so `chgrp` plus `0660` gates who may connect.
  `SO_PEERCRED` gives pid, euid, egid (not supplementary groups); `SO_PEERGROUPS` (4.13) the supplementary groups;
  `SO_PEERPIDFD` (6.5) a pidfd.
- For this project: a group is ambient authority of the user, so it does not separate Claude from the user's other
  processes. `docs/ipc.md` already rejects "a group or a separate user for tools" for this reason.

## Elsewhere

- **xdg-desktop-portal**: D-Bus interfaces (`Screenshot`, `ScreenCast`, `RemoteDesktop`, `InputCapture`,
  `GlobalShortcuts`, `Clipboard`, ...). The app asks, a backend shows a trusted dialog, the answer is a handle (a
  PipeWire node, an fd), and a session object has a lifetime. A `PermissionStore` keeps per-app decisions. The caller's
  identity is the sandbox's app id, so it means something only for sandboxed apps.
- **Wayland** has no permission system. Privileged globals are advertised to everyone unless the compositor filters
  them. `wp_security_context_v1` lets a sandbox engine open a separate listening socket for an app, tagged with
  `sandbox_engine`, `app_id` and `instance_id`, so the compositor can hide privileged globals per client. Some
  compositors filter by executable or desktop file.
- **polkit**: per action id, implicit authorisation `yes`, `no`, `auth_self`, `auth_admin`, with keep. System actions,
  not desktop capture.
- **macOS TCC** (`tccd`): services (ScreenCapture, Accessibility, ListenEvent, PostEvent, Camera, AppleEvents, Full
  Disk Access, ...); an SQLite database per user and one for the system, protected by SIP; the client is a bundle id
  or path bound to a code-signature requirement (`csreq`); prompts, or a Settings toggle for the strongest services;
  persistent until `tccutil reset`. Newer: a system picker so the app gets only the chosen window, and a periodic
  re-prompt for screen recording. Enforced in the system service that owns the resource, not in the app.
  Known weak point: the grant sits on the process, so code injected into a granted app inherits it.

## What TCC costs, and why a compositor need not pay it

TCC's costs: a round trip to `tccd` plus an SQLite lookup on every sensitive call, signature validation (hashing the
binary's pages) for the client's identity, and prompts that block the caller.

Taken over, if wanted:
- Decide once per connection, not per call. At connect, resolve the grants into an in-memory set on the connection;
  later requests test a bit. The data path (frames, input) never consults policy.
- A granted screencast or capture hands out an already authorised stream or fd, scoped to what was chosen (the
  portal and macOS-picker shape), not general capture ability.
- A grant is an object with a lifetime that the compositor can end, with an indicator and a revoke key.

## Freedesktop compatibility

Implement the `org.freedesktop.impl.portal.*` backends (Screenshot, ScreenCast, RemoteDesktop, InputCapture,
GlobalShortcuts), in the compositor or a small sibling, so apps and Flatpaks use the standard API while
`xdg-desktop-portal` stays the frontend. The portal backend and the native IPC (`cctl`) are two front doors to one
grant table and one prompt. The extra D-Bus hop is at session creation only. Grants can be mirrored into the portal's
`PermissionStore` so settings UIs can show and revoke them, while this table stays the authority. Not decided: which
door comes first (portal first helps browsers and Flatpak screen sharing; native first fits `cctl` and Claude).

## Do hashes help? (a correction)

First suggestion was "hash the binary once, cache it by `(path, dev:inode, size, mtime)`, like a `csreq`". On
reflection it mostly does not hold on Linux, and `docs/ipc.md` already says why ("checksums of tool binaries: the
expected hash needs a trusted home, a check-then-run gap, and the threat already needs root").

- Replacing a binary at a **root-owned path** (`/usr/bin`, `/usr/lib`) needs root already. A same-user attacker cannot,
  so a path plus "the file and every parent is root-owned and not group or world writable" (the rule the startup
  tools already use, `docs/control.md`, "Startup grants") gives everything a hash would. A hash adds nothing there,
  and a raw content hash would also break on every package update.
- Apple needs signatures because its third-party apps live in `/Applications` and `~/Applications`, which are
  writable without root, and apps update themselves in place. A path would not prove the file is the one approved.
  The real gain is that a signature identity (signer plus bundle id, not a content hash) survives updates and changes
  when someone else's code takes the name. Linux has no equivalent signer; the package manager's root ownership of the
  path is the equivalent.
- So: trust a root-owned path as is. For a user-writable path (dev builds under `target/`, `~/.local/bin`), do not give
  persistent grants; per-session grants only (a hash pin would only be a convenience there).

## The larger difference: what a grant is keyed on

TCC keys a persistent grant on a program. The built design keys it on a process (the pidfd inode), in memory, never
persisted, never inherited (`docs/control.md`, decisions 1 to 4). That is stronger against a same-user attacker for one
reason: **a fresh process has no grant**. With program-keyed grants, anything of the user can start the granted program
itself and steer it by arguments, environment (`LD_PRELOAD`), config files, plugins or stdin, and it acts with the
grant. TCC leans on hardened runtime (which strips such environment variables) and entitlements against that.
Claude Code is `node` running a script, so a grant on the executable would cover every node program.

If persistent per-program grants were ever added, keep them as a convenience layer that only skips the prompt for a
program the compositor itself started (a startup grant, as built), not as an ambient property of the path.

## Found: the `capture` scope does not stop `grim`

Probed on 2026-12-18, from a process with no grant (Claude Code's shell in the user's session): `cctl screenshot` was
`denied`, but `grim out.png` captured the whole 1920x1080 screen at once, with no prompt. Any process of the user that
can reach `$WAYLAND_DISPLAY` can do the same, since the compositor offers its screen-capture protocol to every client.
So `capture` in `cctl` is a convenience (and what `desk-screenshot` goes through), not a barrier. The same is likely
true of `input` (a virtual-keyboard or virtual-pointer protocol, if the compositor offers one); not probed.

To make it real, bind the capture (and input) protocols only for clients the compositor started or has granted,
the same pidfd-keyed way as `cctl`'s grants (above), or run an untrusted agent without the Wayland socket.

## Open

- Which cost made TCC worrying (per-call lookup, signature checks, prompts)? The first two are avoided above.
- Is a persistent, program-keyed tier wanted at all, given the previous section? The built tiers are startup grants
  (config) and runtime grants (password prompt, per process).
- Portal backend: first, later, or never? It has the same-uid problem as everything else (a portal grant is by app id,
  and an unsandboxed app can claim any id), so it should grant only what the prompt shows and confirms.
- Should the capture protocols be gated by the grant (see "Found")? Today only `cctl` is.
