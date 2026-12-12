# desk

A small desktop environment for Wayland, written in Rust and built for one person's own use, but meant to stay portable and
not depend on a particular system. One repository and one Cargo workspace; each top-level directory is one project.

| Directory | What it is |
|---|---|
| `compositor/` | A minimal Smithay compositor in the spirit of dwl: named workspaces, dwindle and monocle layouts, a built-in lock screen, an IPC socket. Crates `compositor` and `protocol` (the IPC wire format). |
| `player/` | `mpdgrid`, an album-focused MPD frontend (egui). Crates `core` (no toolkit) and `egui`. |
| `deskkit/` | The shared UI kit (theme, keybinds, focus, lists, grids, widgets) in `ui/`, a widget `gallery/` with headless screenshots, and `mockup/`, the browser drafting kit that mirrors the gallery. |

Planned: a hub (launcher and portal), `compositorctl`, a screenshot tool with region selection, sound and network panels, a
file manager. Each becomes a new top-level directory, or goes beside the project it belongs to.

## Working on it

```sh
just check                  # fmt, clippy -D warnings, tests, rustdoc for the whole workspace
just compositor::nested     # the compositor in a window inside the running session
just player::build          # target/release/mpdgrid
just deskkit::gallery       # the widgets on fake data; just deskkit::mockup drafts new ones in the browser
just install                # build the compositor and player packages and install them with pacman (asks for sudo)
```

Needs a recent Rust toolchain, `just`, and for the packages `makepkg`/`pacman` (Arch). Builds are capped and niced so the
machine stays usable. Every project has its own `CLAUDE.md` (what to read first, how the owner likes to work, what not to
touch) and its own `docs/`; the root `CLAUDE.md` has the layout and the conventions for packaging, justfiles and drafting UI.
