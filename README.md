# desk

A small desktop environment for Wayland, written in Rust and built for one person's own use, but meant to stay portable and
not depend on a particular system. One repository and one Cargo workspace; each top-level directory is one project.

| Directory | What it is |
|---|---|
| `compositor/` | A minimal Smithay compositor in the spirit of dwl: named workspaces, dwindle and monocle layouts, the hub toggle on Super, an IPC socket with grants (windows, screenshots, keys and pointer for tools). Crates `compositor`, `protocol` (the IPC wire format), `ctl` (`cctl`, the command line client) and `prompt` (`desk-prompt`, the password prompt for grants). |
| `player/` | `mpdgrid`, an album-focused MPD frontend (egui). Crates `core` (no toolkit) and `egui`. |
| `hub/` | `hub`: the launcher daemon. On a background layer surface: the clock, the machine (CPU, memory, disks, network, battery; processes on request) and the applications as a searchable, sortable list, with its own tools (Wi-Fi, Bluetooth, sound, clipboard, windows, wallpaper, music). Also a small card over the windows. First draft. |
| `authkit/` | The typed password and its PAM check, shared by the lock screen and the grant prompt. |
| `lock/` | `desk-lock`: the lock screen, an ext-session-lock client with PAM unlocking. |
| `screenshot/` | `desk-screenshot`: screen, window and region screenshots, chosen on a keyboard-driven overlay, to a file and the clipboard. |
| `files/` | `desk-files`: a file manager in the terminal. Crates `core` (no UI) and `tui`. |
| `wallpaper/` | An app's wallpaper (picture, blur, dim), shared by the lock screen, the hub and the compositor. |
| `deskmem/` | What the desktop costs in memory, for comparing before and after a change (`just mem`). |
| `deskkit/` | The shared UI kit (theme, keybinds, focus, lists, grids, widgets) in `ui/`, a `gallery/` showing every screen and state of the apps on fake data (with headless screenshots), and `mockup/`, the browser drafting kit that mirrors the gallery. |

Planned: the hub grown out of its first draft, the grants' indicator and revoke key, a bundled font for the password prompt (the desktop's fonts can be changed by any process of the user, which could make its text mislead), a notification daemon with popups and a notification center, sound and network panels, a graphical file manager. Each becomes a new top-level directory, or goes beside the project it belongs to.

## Benchmarks

- [Launcher benchmarks](hub/docs/launcher-benchmarks.md): how fast the hub comes up, against fuzzel, tofi and Vicinae.

## Working on it

```sh
just check                  # fmt, clippy -D warnings, tests, rustdoc for the whole workspace
just compositor::nested     # the compositor in a window inside the running session
just player::build          # target/release/mpdgrid
just deskkit::gallery       # the widgets on fake data; just deskkit::mockup drafts new ones in the browser
just install                # build all the packages (compositor with `cctl`, player, lock, screenshot, hub, files) and install them with pacman (asks for sudo)
```

Needs a recent Rust toolchain, `just`, and for the packages `makepkg`/`pacman` (Arch). Builds are capped and niced so the
machine stays usable. Every project has its own `CLAUDE.md` (what to read first, how the owner likes to work, what not to
touch) and its own `docs/`; the root `CLAUDE.md` has the layout and the conventions for packaging, justfiles and drafting UI.
