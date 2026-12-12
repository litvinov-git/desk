# screenshot: the desktop's screenshot tool

`desk-screenshot` takes a picture of the screen with ext-image-copy-capture (outputs only, shared memory), saves a PNG
and puts it on the Wayland clipboard. One crate: `screenshot/` (package and binary `desk-screenshot`). Paths here are
relative to this directory; shell commands run from the repository root.

    desk-screenshot [region|screen|window] [--all] [--dir DIR] [--file PATH] [--no-save] [--no-copy] [--no-notify]

Read `docs/design.md` for how it works and what is missing.

## Layout

| File | Role |
|---|---|
| `screenshot/src/main.rs` | arguments, the three modes, saving (default `~/Pictures/Screenshots/DATE_TIME.png`), `wl-copy`, `notify-send` |
| `screenshot/src/app.rs` | Wayland: capture sessions of every output, the layer-shell overlay for dragging a region |
| `screenshot/src/image.rs` | pixels: cut, turn, join, scale, PNG; unit tested |
| `screenshot/src/ipc.rs` | the compositor's socket: the active monitor, the focused window's area |

## Checks

    just screenshot::check
    just screenshot::pkg        # builds the package as you; install is the user's: sudo pacman -U via just screenshot::install

## Care

- Test in a nested compositor only (`compositor/docs/testing.md`). It never needs the user's session.
- The tool captures whatever is on screen. Do not leave screenshots in the tree.
