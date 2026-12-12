# hub

The desktop's hub: a large clock, the applications as a grid and quiet system stats, living on a wlr-layer-shell `BACKGROUND` surface
that covers every output, below all regular windows. It shows through on an empty workspace, and when the compositor
hides the windows of a monitor (Super tapped alone). First draft: it works and is meant to be tuned.

## Working on this project

This is the `hub/` project of the desk monorepo (see the root `CLAUDE.md`). One crate, `hub/` (package `hub`, the
binary). Shell commands run from the repository root.

- `docs/overview.md`: how it fits together (the modules, the compositor's side, what could not be verified).
- The look comes from `deskkit` (`deskkit/ui/src/hub.rs`: clock, app tile, stats, where they go). New
  looks are drafted in `deskkit/mockup/` first (root `CLAUDE.md`, "Drafting UI"), then ported; do not tune numbers here.
- Configuration is an environment variable for now: `HUB_ICON_THEME`. The compositor's side (the `hub` namespace, Super, the autostart) is in
  `compositor/compositor/src/config.rs`.

## Checks

    just hub::check        # fmt, clippy -D warnings, tests, rustdoc
    just hub::build

Packaging follows the root convention: `just hub::pkg` builds `pkg/PKGBUILD` as you; `just hub::install` (or the root
`just install`) installs it. Never install or run `sudo` for the user: give them the command.

## Care

- Test only in a nested compositor (`compositor/docs/testing.md`) with your own processes; the single-instance lock
  is per `WAYLAND_DISPLAY`, so a nested hub never meets the session's.
- The hub draws only when something changed (a key, the pointer, the minute, a stats reading). Do not add a frame loop.
- Swap interval is 0: the surface is below other windows and may never get a frame callback; a blocking swap
  would freeze the daemon.

## Open

- Draft, not built: the hub also drawing the windows of light tools in its own process (`docs/single-instance.md`).
- Who restarts the hub when it dies (the `hub-session` loop today, or the compositor itself): see "Open items" in `compositor/docs/status.md`.
