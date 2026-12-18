# Login manager notes
It must be a full login manager, suitable for secure use with many users even on a machine that is used
like a public server. It must be able to handle all the usual services like session starting, keyring
unlock. etc.

Loading into the compositor must be optimized as much as possible without sacrificing any security.

The login manager daemon must be separate from the greeter. The greeter should never see the password and should be prevented from any acceess to the internet of the filesystem. 

systemd should not be a requirement, it should be possible to easily tune the login manager and the
greeter to any init system.

The greeter can be largely unified with the lock.

## Greeter inputs
The greeter's only inputs are the daemon's socket messages and the file descriptors the daemon passes it. Nothing it
shows comes from a user: no user's wallpaper, avatar or config, and no path under `$HOME`. Reasons: a decoder bug in
the pre-auth process, a symlink or race making a privileged reader draw a file the user cannot read, memory abuse
with sparse files of the right length, a user's picture imitating a prompt for the next person at the greeter, and
an encrypted home that is not readable before login anyway.

The wallpaper, fonts and assets reach the greeter as sealed memfds. It then needs no `open()`, and seccomp/Landlock
can deny files altogether.

## System wallpaper
- Set by the admin in `/etc/desk/login.toml` (`wallpaper`, blur, dim). No path argument on the command line, so
  root is never a deputy for a user's path.
- `desk-login wallpaper` prepares it into a root-owned directory (e.g. `/var/lib/desk-login/wallpaper/`, 0755,
  files 0644), reusing the `wallpaper` crate's `prepare` and its stamp (a no-op when nothing changed). Run it from the
  package's install hook or an init-specific pre-start step; it is cheap when the stamp matches.
- Sizes: the preferred mode of each connected output from `/sys/class/drm/*/modes` (no compositor to ask as root),
  and the largest picture as the fallback that `Wallpaper::at` scales over a monitor it was not prepared for.
- The daemon opens the directory without following symlinks, checks root owns it, and passes the pixels on as a
  sealed memfd.

### The safe copy
1. Open the source with `openat2` (`RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS`); where missing, walk the path by
   components with `O_NOFOLLOW|O_DIRECTORY`. `O_NOFOLLOW` alone covers only the last component.
2. `O_NONBLOCK|O_NOCTTY` so a FIFO or device cannot hang the open. `fstat` the fd, not the path: a regular file,
   a size cap, the owner/mode the source's policy asks, and `st_nlink` against hardlink tricks.
3. Read from the fd into memory with a hard cap. Nothing reopens the path.
4. Decode in a child: root opens the fd and passes it on; the child has dropped to an unprivileged user, has
   Landlock and seccomp, no network, no files, only its input and output pipes.
5. Header first: the format by content from an allowlist (JPEG, PNG), the dimensions, `image::Limits`
   (`max_alloc`, largest sides), all before any pixel memory is allocated.
6. The child writes raw `Xrgb8888`, the format `wallpaper` already prepares: no container, metadata, ICC profile,
   trailer or polyglot space. The original bytes are never kept or copied.
7. Root checks the length is exactly `w*h*4` for a sane size, writes with `O_EXCL` to a temporary name in the
   root-owned directory, and renames it into place.

What this guarantees: an image does not execute, the risk is a parser bug, and that is confined to a throwaway,
unprivileged child with nothing to read or send; a compromised child can only return bad pixels, which root checks
by length. Re-encoding to PNG/JPEG would give the greeter a decoder again, so the output stays raw.

### Not now
A per-user greeter look (published by the user, validated and copied by a privileged helper to a root-owned place,
like an avatar) is a separate feature with its own validation. Start with the system wallpaper only.

### Handoff
The compositor's first frame is the system wallpaper (readable from the root-owned path), then it fades to the
user's own wallpaper. With autologin plus lock there is no boundary: the lock runs as the user and reads their own.

## The `wallpaper` crate, meanwhile
Independent of the login manager, harden it for the user's own pictures: fd-based open without following symlinks,
a regular file owned by the expected uid, lower caps (total bytes, not only the sides: `LARGEST` 16384 and `MOST`
16 allow 16 GiB of sparse files), `image::Limits` in `decode`, and `NAME wallpaper` under Landlock/seccomp (one
file in, one directory out, no network). `prepare` takes a directory already, so `desk-login` can call it without
`App::directory`/`base::data_home()`.

## Sandboxing
Decided: the kernel's own mechanisms, set up by our code, with nothing emulated. No syscall forwarding or
interposition (gVisor-style, seccomp-unotify, in-process monitors, microVMs): the processes we confine are small and
ours, so they are written to need nothing, and a deny is simpler and stronger than a monitor.

### Why not forwarding
- The greeter does not need emulated syscalls. Forwarding pays off for a program that insists on having a filesystem;
  ours gets fonts, wallpaper and keymap as memfds and the Wayland socket as a connected fd. An allowlist of `read`,
  `write`, `recvmsg`, `sendmsg`, `mmap` on those fds, `futex` and the clock already denies the rest, enforced by the
  kernel, with no monitor code to trust.
- A forwarder is a new privileged component parsing the sandboxed process's syscall arguments. In-process monitors
  need extra hardware or kernel features to stay out of the target's reach; out-of-process ones (`seccomp-unotify`)
  have time-of-check/time-of-use races on pointer arguments. Plain seccomp has neither problem.
- Each forwarded call costs latency and code, against the boot-time goal. A microVM boundary (libkrun) is a hardware
  wall but with startup time and a large dependency: too much for a login screen or a picture decoder.
- Where it would earn its place: a big unmodified program that opens files, or a library served virtual paths. Not here.

### One crate: `sandbox/`
Used by `desk-login` and by `wallpaper` for the user's own pictures, so a top-level directory by the layout rule. All
the `unsafe` and syscall code is in it, with named profiles (`decoder`, `greeter`) and no per-init configuration: the
daemon applies them itself, so the init system only has to start the daemon. Layers, in order:
1. A fresh process: `exec` of a small helper, or a fork made early before any secret exists. Never fork the live
   daemon: the child would carry PAM state and password buffers.
2. Drop identity: `setgroups(0)`, then gid and uid of a user of its own for the role.
3. Namespaces: net (no interfaces), mount (empty tmpfs root, `pivot_root`), pid, ipc, uts.
4. rlimits: `AS`, `CPU`, `FSIZE=0`, `NOFILE`, `NPROC` (per uid, so a role needs its own), `CORE=0`. These work without
   cgroup delegation, so without systemd.
5. `no_new_privs` and an empty capability set.
6. Landlock with an empty ruleset over every access class the kernel supports.
7. Seccomp-bpf allowlist, applied last, default action `KILL_PROCESS`.

If Landlock or a namespace is missing, the login side fails closed unless the config allows a degraded mode
explicitly. The user-side wallpaper step warns instead, and does not count on user namespaces (hardened kernels turn
them off): Landlock, seccomp and rlimits are what it relies on.

### The decoder child
Only an input pipe and an output pipe. Allowlist about `read`, `write`, `mmap`/`munmap`/`mremap`/`brk`/`madvise`,
`futex`, `clock_gettime`, `rt_sigreturn`, `exit_group`; no `open`, `socket`, `execve` or `clone`. Decode, resize, blur
and dim all happen inside it (all of them work on untrusted dimensions). It returns raw pixels.

### The greeter
- Draws on the CPU into `wl_shm`, as the lock does. No GPU or DRM node, which removes the largest driver attack
  surface; the sandbox has no `/dev` at all.
- No `connect()`: the daemon passes an already-connected Wayland socket fd (`wayland-client` can start from a
  stream). Fonts and wallpaper arrive as memfds, the keymap as an fd from the compositor.
- Allowlist: `read`, `write`, `recvmsg`, `sendmsg`, `epoll`, `mmap` on the passed fds, `futex`, the clock. Empty net
  namespace, empty filesystem.
- Restarted for every login or failure. It holds no secrets, so respawning is free, and a compromised greeter cannot
  carry a fake prompt over to the next user.

### Who sees the keystrokes
Whoever owns the keyboard sees the password, so "the greeter never sees it" means the greeter cannot be that process.
Three parts:
- the daemon (root): PAM and session start;
- the display and input process: the compositor in a greeter mode, an unprivileged user with DRM and input access
  through logind or seatd. While the daemon says a secret prompt is active, it sends keysyms straight to the daemon
  and tells the greeter only to draw a dot. The username is not secret and may go to the greeter;
- the greeter (sandboxed UI): sees prompt text, the dot count, the user list and the wallpaper.

The compositor is in the password's trusted base, so its greeter mode must be a strict, small subset. A separate tiny
input broker (libinput and xkb in a process of their own) is the alternative, at the cost of one more process.
Open decision: start with the compositor and keep the daemon-side socket such that a broker can replace it later.

### The daemon and the session
The daemon cannot be sandboxed heavily: PAM `dlopen`s modules, runs setuid helpers (`unix_chkpwd`; `no_new_privs`
would break them) and needs `setuid`. So it stays small and in Rust, with `mlock` on secrets, `PR_SET_DUMPABLE=0`,
`CORE=0`, and a fixed, length-capped socket protocol as its only parsing of untrusted data. The child that becomes
the user's session is reset completely: all fds closed (`close_range`), rlimits and signal mask restored, environment
scrubbed. Forgetting that is the classic bug.

### Tests
Each profile has tests that run forbidden syscalls inside it (`open`, `socket`, `execve`) and assert the process is
killed. Allowlists break quietly when glibc or Rust std start using a new syscall (`rseq`, `statx`, `clone3`), and an
untested sandbox rots. A static musl build of the decoder helper shrinks its allowlist.

## What each tool does
Each layer stops one thing. They overlap so that one failure opens nothing.

- **Dedicated uid, `setgroups(0)`.** The kernel grants file access by uid and gid. A role owns nothing, has no groups
  (`video`, `input`, `disk`), and reaches only what "other" may. It makes `RLIMIT_NPROC` count per role.
- **Mount namespace, `pivot_root` to an empty tmpfs.** `/` is an empty directory and the old root is unmounted. No path,
  symlink or `..` leads anywhere. Stronger than permissions: there is nothing to open.
- **Net namespace.** No interfaces. No `connect()` reaches anything, abstract unix sockets of the host included.
- **Pid, ipc, uts namespaces.** Other processes, `/proc/PID/mem`, SysV shared memory and the hostname are invisible.
- **rlimits.** `AS` stops a decompression bomb, `CPU` an endless loop, `FSIZE=0` all writing, `NPROC` a fork bomb,
  `NOFILE` fd exhaustion, `CORE=0` memory in dumps. They stop denial of service, not intrusion. No cgroups, no init
  system needed.
- **`no_new_privs`, no capabilities.** `exec` gains no privilege: setuid binaries and file capabilities do nothing. Not
  applied to the daemon: PAM needs its setuid helpers.
- **Landlock.** The process restricts itself, irrevocably, with no root. An empty ruleset over all access classes the
  kernel knows means no filesystem access even for paths the uid could reach. It covers hosts where namespaces are
  unavailable.
- **Seccomp-bpf allowlist, default `KILL_PROCESS`.** A syscall outside the list kills the process before it runs. This
  shrinks the kernel's reachable surface (`open`, `socket`, `execve`, `ptrace`, `mount`, `bpf`, `io_uring` are gone) and
  is the main defence against kernel bugs. It sees register values, not what pointers point to, so it never replaces
  Landlock and namespaces.
- **fd passing (`SCM_RIGHTS`).** The daemon opens what a role needs and hands over the fds. The role cannot open
  anything itself.
- **Sealed memfd (`F_SEAL_WRITE`, `F_SEAL_SHRINK`).** The receiver maps it read-only and can neither change nor shrink it.
  It cannot corrupt what the daemon trusts, and cannot be crashed by a truncation.
- **`openat2` with `RESOLVE_NO_SYMLINKS`.** The kernel refuses symlinks anywhere in the path. `fstat` on the fd
  describes the file actually read.
- **`mlock`, `PR_SET_DUMPABLE=0`, `CORE=0` (daemon).** Secrets stay out of swap, out of dumps, and out of reach of
  `ptrace` and `/proc/PID/mem`.

### Worked case: a malicious PNG owns the decoder
1. It runs code in the child and computes on the pixels it was given.
2. Files: Landlock and the empty root leave nothing to open; seccomp kills `open`.
3. Network: no interfaces; seccomp kills `socket`.
4. Programs and escalation: seccomp kills `execve`; `no_new_privs` and the empty capability set block setuid.
5. Kernel: about ten syscalls remain to attack.
6. Resources: rlimits end the process.

It can write bad pixels to its output pipe. Root's length check handles that.

### What stays open
- A bug in the allowed syscalls, or in Landlock, namespaces or seccomp, is a kernel exploit. This is the residual
  risk; only a VM boundary lowers it, at a cost this design does not accept.
- Pixels can lie. A compromised greeter can draw a false screen. Hence it is restarted for every login and never shows
  user content.
- The daemon and the input-owning process are trusted with the password. Sandboxing the greeter does not change that.

## Input path
Status: designed, nothing built. Open decision at the end.

Existing pieces: the compositor already uses smithay with `backend_libinput` and `backend_session_libseat`; `authkit`
has the zeroizing password entry.

### Implementation
- **Process.** A small `login/display` binary as an unprivileged user. It owns DRM and input through libseat (seatd or
  logind, so no systemd), reads libinput, translates with xkbcommon, and hosts a minimal Wayland server for the
  greeter. A separate binary and not a mode of the compositor: the compositor's wm, ctl/ipc and grants would
  otherwise sit in the password's trusted base. This process is the input broker.
- **Routing.** The daemon drives the PAM conversation and decides each prompt's echo flag (`PAM_PROMPT_ECHO_ON/OFF`);
  the greeter never declares a prompt secret. On a secret prompt the display process stops giving keys to the greeter
  and sends translated entry events (character, backspace, clear, enter, escape) to the daemon. The daemon owns the
  buffer (`authkit` entry, `mlock`) and tells the greeter only a dot count. On a non-secret prompt (the username)
  keys go to the greeter.
- **Channels.** The daemon makes the display link as a `socketpair` when it spawns the display process: no path to
  connect to, nothing to impersonate. Framed, length-capped, each message tagged with a `prompt_id` and a sequence
  number.
- **Greeter surface.** Globals only `wl_compositor`, `wl_shm`, `xdg-shell` or layer-shell, and the output. No
  screencopy, virtual keyboard, input method, text-input or shortcut-inhibit. The seat has no keyboard capability
  while a secret prompt is active. Rendering with pixman on dumb buffers: no GL or mesa in the process. The user
  compositor adopts the scanout state at the handoff, so the seamless handoff still works.

### Build order
1. `login/proto`: the messages, bounded framing, a fuzz target.
2. The daemon's PAM driver and secret buffer.
3. The display process.
4. The greeter UI, in the lock's look.
5. End-to-end test: `uinput` as a virtual keyboard, a canary password; after the login scan what the greeter received
   and its memory for the canary. The test fails if it is found.

### Vulnerabilities and what answers them
1. **Type-ahead race.** The user types username, Enter, password before the secret prompt arrives; the password lands
   in the visible username field. After Enter the display process stops forwarding keys and holds or discards them
   until the daemon announces the next prompt.
2. **Mode confusion.** A compromised greeter draws a password field while keys still go to it; the user cannot tell.
   The display process draws a trusted indicator above the greeter's surface, shown only while keys go to the daemon;
   the greeter has no screencopy to read or imitate it. The hardest problem here.
3. **Logging.** Debug logs of key events put the password in the journal. Input logging is off in the display process,
   not only in secret mode.
4. **Other ways in.** The compositor's ctl and ipc sockets can inject and read input. The display process has none.
5. **Memory residue.** Keysyms and events are copied on stacks and in queues; `zeroize` misses moved copies. Fixed
   buffers, zeroized event structs, `DUMPABLE=0`, `CORE=0`.
6. **Timing side channel.** Per-key dot updates give a compromised greeter the inter-key timing. Updates are
   coalesced to a fixed tick. The dot count shows the length: offer a fixed-width mask.
7. **User-controlled inputs.** Keymap and layout come from system config, never `$HOME` (the wallpaper rule). The
   layout is shown in the trusted indicator. xkb and compose state reset at every prompt (stuck modifiers, half dead
   keys). A password set under another layout will not match: document it.
8. **Escape from the greeter.** Its Wayland surface is the way from the sandboxed greeter into the password's trusted
   base: shm pool truncation (SIGBUS), huge buffers, protocol edge cases. Cap sizes, minimal globals, fuzz the server
   side, sandbox this process too (Landlock, seccomp, ioctl argument filters). libseat passes the device fds, so it
   needs no `open` on devices.
9. **Hostile input devices.** A BadUSB keyboard types guesses; a flooding device is a DoS. Rate-limit, bound the event
   queue, rely on PAM `faillock` for guessing. Physical access is largely out of scope.
10. **VT switch and session loss.** When libseat disables the devices, drop buffered keys and cancel the PAM attempt so
    the buffer is cleared.
11. **Stale or replayed events.** `prompt_id` and sequence numbers; mismatches are discarded.
12. **Accessibility.** An on-screen keyboard drawn by the greeter would see every click, so the trusted side would have
    to draw it. Left out for now: a known gap.

### Open decision
Separate minimal `login/display` binary (recommended) or a greeter mode of the existing compositor.
