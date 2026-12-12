# screenshot: the desktop's screenshot tool

`desk-screenshot` takes a picture of the screen with ext-image-copy-capture (outputs only, shared memory), saves a PNG
and puts it on the Wayland clipboard. One crate: `screenshot/` (package and binary `desk-screenshot`). Paths here are
relative to this directory; shell commands run from the repository root.

    desk-screenshot [region|screen|window] [--all] [--dir DIR] [--file PATH] [--no-save] [--no-copy] [--no-notify]

Without a mode it opens the overlay, where the screen, a window or a region is chosen by key or pointer.
Read `docs/design.md` for how it works and what is missing.

## Layout

| File | Role |
|---|---|
| `screenshot/src/main.rs` | arguments, the modes, saving (default `~/Pictures/Screenshots/DATE_TIME.png`), `wl-copy`, `notify-send` |
| `screenshot/src/app.rs` | Wayland: capture sessions of every output, the layer-shell overlays, their drawing (`deskkit::capture`) |
| `screenshot/src/select.rs` | what is chosen and how keys and the pointer change it; no Wayland, unit tested |
| `screenshot/src/image.rs` | pixels: cut, turn, join, scale, PNG; unit tested |
| `screenshot/src/ipc.rs` | the compositor's socket: the active monitor, the focused window's area, all shown windows' areas |

## Checks

    just screenshot::check
    just screenshot::pkg        # builds the package as you; install is the user's: sudo pacman -U via just screenshot::install

## Care

- Test in a nested compositor only (`compositor/docs/testing.md`). It never needs the user's session.
- The tool captures whatever is on screen. Do not leave screenshots in the tree.
