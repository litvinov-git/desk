# Extremely simple rust compositor
The goal is to create a smithay compositor based on the dwl structure, replacing some of its features. All workspaces should be named, no tags - just workspaces. Each monitor always shows exactly one workspace. The only layouts should be dwindle and monocle, a layout should be per workspace. No support for gaps or animations. The code should be minimal, but modularized. No runtime configuration for now. It should be possible to declare workspaces to have certain apps (like the corresponding hyprland feature with workspaces opening things when they are empty)

## Working on this project

The paragraph above is the original brief. Read these before changing things:

- `README.md`: what the compositor does, its keys and its source layout.
- `docs/architecture.md`: how the code fits together and what to watch out for.
- `docs/testing.md`: how to test without a TTY and without risking the session.
- `docs/ipc.md`: the IPC and tool architecture, and its security design.
- `docs/control.md`: the agreed design for grants, the password prompt and
  desktop control (screenshots, input) for tools and Claude. Not built yet.
- `docs/status.md`: history, decisions, the installed state and open items.

### How the user likes to work

- Ask until the task is clear before starting something big.
- Commit only when asked. Work happens on `main`, which is pushed to `origin`
  (`git@github.com:litvinov-git/compositor.git`) when asked.
- Configuration stays separate from the core: values in `config.rs`, types in
  `settings.rs`, behaviour reachable through `api.rs`. Only `main.rs` reads
  `config::CONFIG`.
- Minimal and modular; share code rather than repeat it. Check input, monitor,
  protocol and popup edge cases against Smithay's anvil (MIT, code may be
  followed) and niri (GPL-3.0, behaviour reference only, copy nothing).
- UI takes its style from the user's `litvinov-git/mpdgrid`: dark, square
  corners, and fastframe crates where they fit.

### Checks before calling work done

    cargo fmt --check && cargo clippy --all-targets && cargo test
    cargo build --release

### Care

- The installed binary is the user's login session. Never install, or run
  `sudo`, for them; give them the command.
- Never leave test code (the script hook, a stand-in PAM rule, forced battery
  values) in the tree, and never build a release with it.
- `pkill -x compositor` matches the user's real session too. Signal only
  processes you started, by their id.
