# `deskkit/ui/src/hub.rs`

The hub's pieces, ported from the drafts `hub` and `clock` (`deskkit/mockup/drafts/`, shared builders in
`hub-parts.js`). The machine's panel is `monitor.md`.

- `split(ui, panel, main)`: the player's split view (`layout::side_panel` with its default sides): the panel on the left
  of a wide window, on top of a tall one, `main` in the rest with the grid page's margins. There is no playbar, so a wide
  panel keeps its bottom margin.
- `slots(area) -> Slots` and `place(ui, rect, add)`: the apps' page: `prompt`, a 480 pt column kept 44 pt high whether
  the search or sort guide is open or not, so the grid does not move; `grid`, the rest. `column(rect)` is the 480 pt
  column of a rectangle (for the keybinds).
- `clock(ui, time, date, size)`: centred; the time at `size` in full brightness, the date under it (0.14 of the size, 15
  to 26 pt) soft. `clock_height(size)` is the room it takes.
- `app_tile(ui, fit, lit, name, description, icon)`: `grid::cell` with `image::Picture::Icon` (`ICON`, 64 pt), no plate, the name and description centred under it; without
  an icon, the name's first letter, weak. The grid
  is `items::grid` with `TILES` (at least 140 pt wide, 0.75 as high).
- The search field itself is `widgets::field` with `Input::search`, as everywhere.

The hub binary (`hub/`) uses all of it; the gallery's `hub` specimen is the same page on fake data.
