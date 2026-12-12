# Design

## Modes

- `region` (default): captures every monitor, shows each one dimmed on a wlr-layer-shell overlay (layer `overlay`,
  exclusive keyboard, anchored on all sides), and lets the user drag a rectangle with the left button; the rectangle
  shows undimmed with a one pixel frame. The region is taken from the frozen picture, so what moves meanwhile does not
  matter. Escape, `q` or the right button cancels (exit status 1, nothing is saved). A click without a drag does nothing.
  A region lives on one monitor: it is clipped to the monitor the drag started on.
- `screen`: the monitor with the focus (the compositor's IPC `monitors`, the first monitor without it). `--all` joins
  all monitors by their logical positions, at the finest scale among them.
- `window`: the focused window. The compositor reports its monitor and area in the IPC `focused` reply (`monitor`,
  `area`); the monitor's picture is cut to it, borders included. The picture is of the screen, so a window covered by
  another one is shown covered. Needs `COMPOSITOR_SOCKET`, which the compositor sets for what it starts.

## Output

A PNG (RGB, fast compression) in `~/Pictures/Screenshots/YYYY-MM-DD_HH-MM-SS.png` (`-2`, `-3` ... if taken), made
with `--dir` or `--file` elsewhere. Copying runs `wl-copy --type image/png` (package `wl-clipboard`; the compositor
offers the data-control protocols it needs to keep serving the clipboard after the tool exits). A notification is sent
with `notify-send` if there is one. If saving works and copying does not, the exit status is still 0 and the message says
so.

## Protocols

ext-image-capture-source-v1 (output sources), ext-image-copy-capture-v1 (shared memory buffers `Xrgb8888`/`Argb8888`),
wlr-layer-shell, wl_seat. The compositor's capture support (`compositor/compositor/src/render/capture.rs`) already
existed for `grim` and the portal; the only compositor change for this tool is the `monitor` and `area` fields of
`Focused` in `compositor/protocol`.

## Suggested keybinds

They are in the compositor's `config.rs`:

| Key | Command |
|---|---|
| `Print` | `desk-screenshot region` |
| `Shift+Print` | `desk-screenshot screen` |
| `Ctrl+Print` | `desk-screenshot window` |

Other possibilities: `desk-screenshot region --no-save` (clipboard only), `desk-screenshot screen --all --dir /tmp`.

## Not done

- Toplevel capture (ext-foreign-toplevel-list and the toplevel capture source): the window mode crops the screen, so
  covered or off-screen windows cannot be captured. It would need compositor work in `render/capture.rs`.
- A region across monitors; a size readout while dragging; adjusting or moving the region after the drag; a cursor
  shape (the default arrow is shown); annotation.
- Rotated monitors: the picture is turned by the frame's `transform` (counter-clockwise quarter turns) and the area is
  taken in the rotated space; this was not tried on a rotated monitor.
- Buffer scale other than the ratio of the picture to the logical size; fractional scales are cut with rounding.
