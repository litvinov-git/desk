# Overview

`hub` is a daemon: one process, one background layer surface per output, drawn with egui (deskkit's look) through
EGL. Source in `hub/src/`:

| File | Role | Knows Wayland? |
|---|---|---|
| `main.rs` | flags, the per-display single-instance lock (`$XDG_RUNTIME_DIR/hub-<display>.lock`) | no |
| `apps.rs` | XDG desktop entries (all `applications` dirs, `Exec` field codes, `OnlyShowIn`, `NoDisplay`; entries whose `TryExec` or `Exec` program is not installed are left out), fuzzy search with `nucleo-matcher` (name x4, keywords x2, description, id), launching | no |
| `icons.rs` | freedesktop icon theme lookup (`index.theme` directories and `Inherits`, then `hicolor`, then `pixmaps`), PNG (`png`) and SVG (`resvg`) decoding | no |
| `clock.rs` | local time via `localtime_r`, as text | no |
| `ui.rs` | the egui side: the clock and machine panel, search, sort and app grid, using `deskkit` (`grid`, `hub`, `items`, `monitor`, `prompt`, `routing`, `system`) | no |
| `status.rs`, `status/wifi.rs` | Wi-Fi (nl80211), Bluetooth (sysfs, rfkill, BlueZ over D-Bus), volume (`wpctl`, else `pactl`), screen brightness, read on their own thread | no |
| `zoom.rs` | the Ctrl +/- zoom: kept in `$XDG_STATE_HOME/hub/zoom`, pointer input divided by it | no |
| `input.rs` | Wayland key events as egui events | keysyms |
| `wl.rs` | smithay-client-toolkit: layer surfaces, seat, EGL (glutin) and `egui_glow`, the event loop | yes |

## Behaviour

- The surface is `Layer::Background`, anchored on all sides, exclusive zone -1 (the whole output, under panels),
  keyboard interactivity `OnDemand`, namespace `hub`. The compositor decides when it has the keyboard (see
  `compositor/docs/architecture.md`, "The hub"). When it gets the keyboard the search is cleared and being typed, and the
  first application is highlighted.
- The page is split in two (`deskkit::hub::split`): on the left (on top of a tall screen) the time and the machine
  (`deskkit::monitor`); in the rest the applications as tiles (`items::grid`, `hub::TILES`: icon and name). The look is
  the hub's own (`design.md`).
- The grid works as the player's albums do (except that the search is open from the start), with the desktop's keys (`deskkit::routing::single_list`, default
  `Keymap`): `f` searches and `s` sorts (name, new, random, `i` invert), both opening above the grid; `i j k l` and the
  arrows move; `?` shows the keys in the panel's place; Esc unwinds a step at a time; Enter or a click launches and closes
  the search. "New" is by the desktop file's status change time (when it was installed). Tab does nothing. The compositor
  brings the windows back when the new window appears. `Exec` runs through `sh -c '{ ... ; } &'` so the hub never
  collects zombies. `Terminal=true` apps run with `$TERMINAL -e` (xterm if unset).
- The processes are listed by CPU or memory: `s` then `c` or `m`, or a click on the column's glyph. The order is kept
  while the hub runs.
- Ctrl `+`, `-` and `0` zoom (egui's zoom factor on top of the output's scale); it is remembered. The zoom changes the
  apps and the keybinds list, not the panel: that is sized to the screen's height (`monitor::scale`), so it stays as large
  until the zoom would take it under 0.75 of the draft's scale.
- Bluetooth lists the connected devices only; with none it says "none connected". Paired devices are not shown.
- The clock is looked at once a second and redraws on the minute. The machine is read every 2 s, and only when a frame
  callback comes: the hub asks for one when a reading is due, so nothing is read while the compositor does not draw it
  (the screen is locked, or windows cover the hub: `render/frames.rs`). The graphs hold the last 60 readings and have
  no gap marks. The links and levels (`status.rs`) are asked for with each reading and arrive when they arrive; what
  the machine lacks, or what does not answer, is left out.
- The pointer highlights the tile it moves over, scrolls the grid with the wheel or a touchpad and shows the hand over a
  tile. Where it rests when it arrives (the windows were hidden under it) does not take the highlight.
- Icons are loaded when a tile is first drawn and cached as textures per icon name, rendered for the sharpest output's
  scale.

## Not done / unverified

- Not tried: a Bluetooth device connected, a click on a tile. The panel's size on a 2560x1440 screen was checked in the
  gallery only.
- Fractional scaling is not handled (integer buffer scale only).
- No recents or favourites, no localized names. SVG icons with an embedded raster picture come out empty (`resvg` is
  built without `raster-images`).
- The layer surface gets its output from `wl_output`; a hot-plugged output gets a surface when it appears.
