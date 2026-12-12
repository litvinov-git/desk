# Overview

`hub` is a daemon: one process, one background layer surface per output, drawn with egui (deskkit's look) through
EGL. Source in `hub/src/`:

| File | Role | Knows Wayland? |
|---|---|---|
| `main.rs` | flags, the per-display single-instance lock (`$XDG_RUNTIME_DIR/hub-<display>.lock`) | no |
| `apps.rs` | XDG desktop entries (all `applications` dirs, `Exec` field codes, `OnlyShowIn`, `NoDisplay`), fuzzy search with `nucleo-matcher` (name x4, keywords x2, description, id), launching | no |
| `icons.rs` | freedesktop icon theme lookup (`index.theme` directories and `Inherits`, then `hicolor`, then `pixmaps`), PNG (`png`) and SVG (`resvg`) decoding | no |
| `clock.rs` | local time via `localtime_r`, as text | no |
| `ui.rs` | the egui side: the results and stats, using `deskkit` (`hub`, `items`, `prompt`, `routing`, `system`) | no |
| `input.rs` | Wayland key events as egui events | keysyms |
| `wl.rs` | smithay-client-toolkit: layer surfaces, seat, EGL (glutin) and `egui_glow`, the event loop | yes |

## Behaviour

- The surface is `Layer::Background`, anchored on all sides, exclusive zone -1 (the whole output, under panels),
  keyboard interactivity `OnDemand`, namespace `hub`. The compositor decides when it has the keyboard (see
  `compositor/docs/architecture.md`, "The hub"). When it gets the keyboard the search is cleared and being typed.
- The keys are the desktop's (`deskkit::routing::single_list`, default `Keymap`): typing searches; Esc leaves the field
  (and closes an empty search), then `i`/`k` or the arrows move, `f` searches again, `s` sorts (name, `i` invert), `?`
  lists the keys. Enter or a click launches. Tab does nothing, as in the other apps. The compositor brings the windows back
  when the new window appears. `Exec` runs through `sh -c '{ ... ; } &'` so the hub never collects zombies.
  `Terminal=true` apps run with `$TERMINAL -e` (xterm if unset).
- Time and stats are looked at once a second; the screen is redrawn only if the minute or a shown number changed.
- Icons are loaded when a row is first drawn and cached as textures per icon name, rendered for the output scale.
- Arrangements (`deskkit::hub::Arrangement`): `centred`, `split`, `corner`; the geometry is `deskkit::hub::slots`.

## Not done / unverified

- No cursor image is set on the hub's surface; fractional scaling is not handled (integer buffer scale only).
- No scrolling of the results (the highlight scrolls the window of rows), no recents or favourites, no localized names.
- The layer surface gets its output from `wl_output`; a hot-plugged output gets a surface when it appears.
