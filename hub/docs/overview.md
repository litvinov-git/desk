# Overview

`hub` is a daemon: one process, one background layer surface per output, drawn with egui (deskkit's look) through
EGL. Source in `hub/src/`:

| File | Role | Knows Wayland? |
|---|---|---|
| `main.rs` | flags, the per-display single-instance lock (`$XDG_RUNTIME_DIR/hub-<display>.lock`) | no |
| `apps.rs` | XDG desktop entries (all `applications` dirs, `Exec` field codes, `OnlyShowIn`, `NoDisplay`; entries whose `TryExec` or `Exec` program is not installed are left out), fuzzy search with `nucleo-matcher` (name x4, keywords x2, description, id), launching | no |
| `icons.rs` | freedesktop icon theme lookup (`index.theme` directories and `Inherits`, then `hicolor`, then `pixmaps`), PNG (`png`) and SVG (`resvg`) decoding | no |
| `clock.rs` | local time via `localtime_r`, as text | no |
| `ui.rs` | the egui side: the clock and machine panel, search and app grid, using `deskkit` (`hub`, `items`, `monitor`, `prompt`, `routing`, `system`) | no |
| `input.rs` | Wayland key events as egui events | keysyms |
| `wl.rs` | smithay-client-toolkit: layer surfaces, seat, EGL (glutin) and `egui_glow`, the event loop | yes |

## Behaviour

- The surface is `Layer::Background`, anchored on all sides, exclusive zone -1 (the whole output, under panels),
  keyboard interactivity `OnDemand`, namespace `hub`. The compositor decides when it has the keyboard (see
  `compositor/docs/architecture.md`, "The hub"). When it gets the keyboard the search is cleared and being typed.
- The page is split like the player's (`deskkit::hub::split`): on the left (on top of a tall screen) the time and the
  machine (`deskkit::monitor`); in the rest the search field or the sort guide, a 480 pt column, and under it the
  applications as tiles (`items::grid`: 64 pt icon, name, description). `?` shows the keys where the tiles are.
- The keys are the desktop's (`deskkit::routing::single_list`, default `Keymap`): typing searches, and the arrows move
  in the grid meanwhile; Esc leaves the field (or closes an empty search, which puts the highlight on the first app),
  then `i j k l` or the arrows move, `f` searches again, `s` sorts (name, `i` invert), `?` lists the keys, and another
  Esc drops the highlight (a move or Enter brings it back). Enter or a click launches. Tab does nothing, as in the other
  apps. The compositor brings the windows back when the new window appears. `Exec` runs through `sh -c '{ ... ; } &'` so the hub never collects zombies.
  `Terminal=true` apps run with `$TERMINAL -e` (xterm if unset).
- The clock is looked at once a second and redraws on the minute. The machine is read every 2 s, and only when a frame
  callback comes: the hub asks for one when a reading is due, so nothing is read while the compositor does not draw it.
  The compositor today sends callbacks to the hub while windows cover it too (`render/frames.rs`); only a locked screen
  stops the readings. The graphs hold the last 60 readings and have no gap marks.
- The pointer highlights the tile it moves over, scrolls the grid with the wheel or a touchpad and shows the hand over a
  tile. Where it rests when it arrives (the windows were hidden under it) does not take the highlight.
- Icons are loaded when a tile is first drawn and cached as textures per icon name, rendered for the sharpest output's
  scale.

## Not done / unverified

- Fractional scaling is not handled (integer buffer scale only).
- No recents or favourites, no localized names. SVG icons with an embedded raster picture come out empty (`resvg` is
  built without `raster-images`).
- The layer surface gets its output from `wl_output`; a hot-plugged output gets a surface when it appears.
