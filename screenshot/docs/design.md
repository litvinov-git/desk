# Design

## Modes

- No mode (`Print`, the desktop entry): the overlay. Every monitor is captured first, then shown frozen on a
  wlr-layer-shell overlay (layer `overlay`, exclusive keyboard, anchored on all sides), dimmed except for what would be
  taken (slightly all over while that is a whole screen), with a key guide (`deskkit::capture`).
- `region`: the same overlay, starting with a region (as after `r`).
- `screen`: the monitor with the focus (the compositor's IPC `monitors`, the first monitor without it). `--all` joins
  all monitors by their logical positions, at the finest scale among them.
- `window`: the focused window. The compositor reports its monitor and area in the IPC `focused` reply (`monitor`,
  `area`); the monitor's picture is cut to it, borders included. The picture is of the screen, so a window covered by
  another one is shown covered. Needs `COMPOSITOR_SOCKET`, which the compositor sets for what it starts.

## The overlay

There are no modes to enter for the common pictures: what is lit is the whole screen, a window or a region, and the
pointer or a key goes to it directly. It starts on the whole screen of the focused monitor. The key guide is two pills at
the bottom, Window and Region, in larger text, with a light passing through the text once as it opens (0.7 s; after that nothing is redrawn without
input).

| Key | Screen lit | Window lit | Region lit |
|---|---|---|---|
| Enter, Space | take the screen | take the window | take the region |
| `w` | take the focused window | take the window | take the focused window |
| `m` | take the screen | take its monitor | take its monitor |
| `r` | choose a region | choose a region | nothing |
| `i j k l`, arrows | light a window that way | the window that way | move by 20 |
| Shift + those | | | resize by 20: right and down grow, left and up shrink |
| Ctrl, with or without Shift | | | by 1 instead of 20 |
| Esc | cancel | back to the screen; cancel if the pointer lit it | back to the screen |

Key presses after `Print`:

The keys can follow `Print` at once: the compositor starts the tool with an xdg-activation token and holds what is typed
until the overlay, which the tool activates with that token, has the keyboard (`Action::Open`, for one second at most).
Under a compositor that does not do this, keys pressed before the overlay is up go to the window that has the keyboard.

| Picture | Keys |
|---|---|
| the screen | Enter |
| the focused window | `w` |
| another window | motions, Space; or a click on it |
| a region | a drag |
| a region, adjusted | `r` (or a drag with Shift held), drags or motions, Space |

- A region asked for (`r`, the Region pill, `desk-screenshot region`) or kept with Shift is taken only when confirmed
  (Enter, Space, a click inside it): a drag draws it anew. Esc goes back to the screen, where a drag takes at once
  again.
- Pointer: moving lights the window under it, or the monitor where there is none; a click takes what is lit under the
  pointer; dragging with the left button takes the region when the button comes up, unless it is to be adjusted (see
  above); the right button is Esc; the guide's pills can be clicked, and over them the pointer lights
  nothing. A resting pointer lights nothing, so Enter takes the screen until the pointer moves.
- The motions start from the focused window, and walk the windows of all monitors. Where no window lies that way they go
  to the monitor that way, so a monitor without windows can be chosen.
- A press that moves less than 8 pixels is a click: a drag takes the picture at once, so a shaky click must not be one.
- A region lives on one monitor and is kept inside it; it starts centred, half the monitor's size. Growing against an
  edge extends the other side. It is remembered while stepping back.
- A window is taken from the frozen picture: its rectangle, border included. Covered windows show what covers them. The
  list comes from the compositor's `window-areas` (shown windows, no titles); a compositor without that command gives
  only the focused window, and without the socket there is no window choice.
- Binds are matched by `deskkit::input`, so they work on any keyboard layout, with exact modifiers. Only the motions
  repeat while held. The guide shows only `w` and `r` (not `r` while a region is
  being chosen); there is no `?`.
- The motion keys come from `deskkit::keys::Keymap` (the defaults), `w`, `r` and `m` from `capture::Binds`; there is
  no config file.
- Cancelling exits with status 1 and saves nothing.
- Drawing is on the CPU (`deskkit::raster`): a bright, a veiled and a dimmed copy of each monitor's picture, the lit
  rows copied from the bright one (the veiled one for a whole screen) over the dimmed, then egui's frame and guide on the lit monitor. Only monitors whose content changed are redrawn.
  A whole buffer scale is rendered at the monitor's pixels; a fractional one at logical size.

## Output

A PNG (RGB, fast compression) in `~/Pictures/Screenshots/YYYY-MM-DD_HH-MM-SS.png` (`-2`, `-3` ... if taken), made
with `--dir` or `--file` elsewhere. Copying runs `wl-copy --type image/png` (package `wl-clipboard`; the compositor
offers the data-control protocols it needs to keep serving the clipboard after the tool exits). A notification is sent
with `notify-send` if there is one. If saving works and copying does not, the exit status is still 0 and the message says
so.

## Protocols

ext-image-capture-source-v1 (output sources), ext-image-copy-capture-v1 (shared memory buffers `Xrgb8888`/`Argb8888`),
wlr-layer-shell, wl_seat. The compositor's capture support (`compositor/compositor/src/render/capture.rs`) already
existed for `grim` and the portal; its changes for this tool are the `monitor` and `area` fields of `Focused` and the
`window-areas` command in `compositor/protocol`. The latter is open without a grant: rectangles only, which `focused`
and `run` focus already let any client of the socket collect one by one.

## Keybinds

They are in the compositor's `config.rs`:

| Key | Command |
|---|---|
| `Print` | `desk-screenshot` (the overlay) |
| `Shift+Print` | `desk-screenshot screen` |
| `Ctrl+Print` | `desk-screenshot window` |

Other possibilities: `desk-screenshot region --no-save` (clipboard only), `desk-screenshot screen --all --dir /tmp`.

## Not done

- Toplevel capture (ext-foreign-toplevel-list and the toplevel capture source): windows are cropped from the screen, so
  covered or off-screen windows cannot be captured. It would need compositor work in `render/capture.rs`.
- A region across monitors; every monitor at once from the overlay (`screen --all`); a size readout; dragging an
  existing region or its edges; a cursor shape (the default arrow is shown); annotation.
- Nothing stops a second overlay from being started over the first (`Print` while it is open).
- Only `Xrgb8888` and `Argb8888` capture buffers are read; a compositor offering only other shared memory formats
  (headless sway with its GLES renderer does) is refused.
- Rotated monitors: the picture is turned by the frame's `transform` (counter-clockwise quarter turns) and the area is
  taken in the rotated space; this was not tried on a rotated monitor.
- Buffer scale other than the ratio of the picture to the logical size; fractional scales are cut with rounding.
