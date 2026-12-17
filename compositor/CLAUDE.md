# Extremely simple rust compositor
The goal is to create a smithay compositor based on the dwl structure, replacing some of its features. All workspaces should be named, no tags - just workspaces. Each monitor always shows exactly one workspace. The only layouts should be dwindle and monocle, a layout should be per workspace. No support for gaps or animations. The code should be minimal, but modularized. Runtime configuration is only the look and basic keys (`compositor.toml`, `user.rs`); the rest is `config.rs`. It should be possible to declare workspaces to have certain apps (like the corresponding hyprland feature with workspaces opening things when they are empty)

## Working on this project

This is the `compositor/` project of the desk monorepo (see the root `CLAUDE.md`). It was the repo
`litvinov-git/compositor`; its history is kept. Four crates, in one Cargo workspace with the rest of the desktop:
`compositor/` (the binary, package `compositor`), `protocol/` (the IPC wire format, package `protocol`) `ctl/`
(package and binary `cctl`, the command line client) and `prompt/` (package and binary `desk-prompt`, the password
prompt the compositor starts for grants). Paths in this file and in `docs/` are relative to this directory; shell commands run
from the repository root (`~/desk`).

The paragraph above is the original brief. Since then the user asked for optional gaps, rounded corners and a
wallpaper (`README.md`, Looks). Read these before changing things:

- `README.md`: what the compositor does, its keys and its source layout.
- `docs/architecture.md`: how the code fits together and what to watch out for.
- `docs/testing.md`: how to test without a TTY and without risking the session.
- `docs/ipc.md`: the IPC and tool architecture, and its security design.
- `docs/control.md`: the design for grants, the password prompt and desktop
  control (screenshots, input) for tools and Claude; built except the indicator
  and revoke key (see its last section). `ctl/` is `cctl`, the client.
- `docs/permissions-notes.md`: notes comparing groups, portals and macOS TCC with the grant design (not a design).
- `../lock/CLAUDE.md`: the lock screen is its own program, `desk-lock`; the compositor only speaks ext-session-lock and
  starts it. `../screenshot/CLAUDE.md`: the screenshot tool.
- `docs/status.md`: history, decisions, the installed state and open items.

### How the user likes to work

- Ask until the task is clear before starting something big.
- Commit only when asked. Work happens on `main` of the desk repo; push only when asked (`origin` is
  `git@github.com:litvinov-git/desk.git`; the old `litvinov-git/compositor` is no longer the home of this code).
- Configuration stays separate from the core: values in `config.rs`, types in
  `settings.rs`, behaviour reachable through `api.rs`. Only `main.rs` reads
  `config::CONFIG`.
- Minimal and modular; share code rather than repeat it. Check input, monitor,
  protocol and popup edge cases against Smithay's anvil (MIT, code may be
  followed) and niri (GPL-3.0, behaviour reference only, copy nothing).
- UI takes its style from the desktop's own `deskkit/` (and the player in `player/`): dark, square
  corners, and fastframe crates where they fit.

### Checks before calling work done

    just compositor::check     # fmt, clippy and tests of `compositor` and `protocol`
    cargo build --release -p compositor

`just check` at the root runs everything in the workspace; use it when you touched `protocol` (the player and tools may
depend on it) or the shared lockfile. The lockfile and `target/` are the workspace's, not this project's.
Formatting here keeps rustfmt defaults (`rustfmt.toml` in this directory); the rest of the tree uses 120 columns.

### Care

- `just compositor::pkg` builds `pkg/PKGBUILD` (it builds the checkout, no download); `just compositor::install` installs it.
- The installed binary is the user's login session. Never install, or run
  `sudo`, for them; give them the command.
- Never leave test code (the script hook, a stand-in PAM rule in `lock/`, forced battery
  values) in the tree, and never build a release with it.
- `pkill -x compositor` matches the user's real session too. Signal only
  processes you started, by their id.
