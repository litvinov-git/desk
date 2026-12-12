# `deskkit/ui/src/hub.rs`

The hub's pieces, ported from the drafts `hub`, `clock` and `system-stats` (`deskkit/mockup/drafts/`, shared builders in
`hub-parts.js`).

- `slots(area) -> Slots` and `place(ui, rect, add)`: where the parts go, top to bottom: the clock; `prompt`, a 480 pt
  column kept 44 pt high whether the search or sort guide is open or not, so the grid does not move; `grid`, the whole
  width; `stats` at the foot. `time_size` is 17% of the height (no more than a quarter of the width, 48 to 200 pt).
  `column(rect)` is the 480 pt column of a rectangle (for the keybinds).
- `clock(ui, time, date, size)`: centred; the time at `size` in full brightness, the date under it (0.14 of the size, 15
  to 26 pt) soft.
- `app_tile(ui, fit, lit, name, description, icon)`: `grid::cell` with `image::Picture::Icon` (`ICON`, 64 pt), no plate, the name and description centred under it; without
  an icon, the name's first letter, weak. The grid
  is `items::grid` with `TILES` (at least 140 pt wide, 0.75 as high).
- `stats(ui, &[Stat { label, value, fraction }], battery)`: label (small), value (body), both weak, and a `BAR_W` x 2 pt
  bar, 20 pt high, 28 pt between stats, centred; the battery, if any, follows as `battery.md`'s indicator.
- The search field itself is `widgets::field` with `Input::search`, as everywhere.

The hub binary (`hub/`) uses all of it; the gallery's `hub` specimen is the same page on fake data.
