# `deskkit/ui/src/hub.rs`

The hub's pieces and its look, ported from `deskkit/mockup/free/narrow.html`. The machine's panel is `monitor.md`.

The hub alone has its own look: a black ground and the greys of `theme::quiet`, no accent, and the bundled Figtree. The
other apps keep the theme's. The theme file does not change these colours.

- `split(ui, panel, main)`: applies the look, then the panel at the left of a wide window (560 pt with its margins on a
  screen 1080 pt high, larger on a higher one: `monitor::scale`) or at the top of a tall one, and `main` in the rest.
- `head(ui, controls)`: the band above the grid where the search field or the sort guide opens, so the grid does not move
  when they close.
- `TILES`: the grid's sizes; 7 columns at 1920 pt, more on a wider screen.
- `app_tile(ui, fit, lit, name, icon)`: the icon (`ICON`, 80 pt) and the name; without an icon, the name's first letter.
  The highlighted tile has a square plate behind it. The whole tile is clicked.
- `keys(ui, pairs)`: the keybinds list where the panel is.
- The search field is `widgets::field` with `Input::search`, as everywhere: a line under it while it has the keyboard.

The hub binary (`hub/`) uses all of it; the gallery's `hub` and `hub keys` specimens are the same on fake data.
